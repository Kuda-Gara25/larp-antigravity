//! Zero-overhead structured telemetry (`telemetry.jsonl` & `session_summary.json`)
//! for Larp - Antigravity v0.4.
//!
//! All formatting, NVML sensor polling, Win32 process disk I/O sampling,
//! percentile math, and disk I/O run on a dedicated background thread fed by a
//! bounded `sync_channel` via non-blocking `try_send`, so the render and
//! command-recording threads never allocate or wait on disk.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const BUILD_LABEL: &str = "Larp-Antigravity-0.8.0";
const STUTTER_THRESHOLD_US: u32 = 50_000;
const MAX_INTERVAL_HISTORY: usize = 120_000;
const MAX_HOTSPOT_ENTRIES: usize = 256;

// Lock-free atomic profiler counters updated across crates (0 FPS overhead).
static BVH_BUILDS: AtomicU64 = AtomicU64::new(0);
static BVH_REFITS: AtomicU64 = AtomicU64::new(0);
static BVH_TLAS_BUILDS: AtomicU64 = AtomicU64::new(0);
static BVH_BLAS_BUILDS: AtomicU64 = AtomicU64::new(0);
static BVH_INSTANCES: AtomicU64 = AtomicU64::new(0);
static AUDIO_UNDERRUNS: AtomicU64 = AtomicU64::new(0);
static DSTORAGE_SERVED_BYTES: AtomicU64 = AtomicU64::new(0);
static DSTORAGE_SERVED_HITS: AtomicU64 = AtomicU64::new(0);
static PLACEMENT_MODE: AtomicU64 = AtomicU64::new(0);
static SOFT_CPUSET_BINDS: AtomicU64 = AtomicU64::new(0);
static HARD_AFFINITY_BINDS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
struct HotspotEntry {
    kind: &'static str,
    calls: u64,
    total_us: u64,
    max_us: u64,
    compiled: bool,
}

static HOTSPOTS: OnceLock<Mutex<HashMap<String, HotspotEntry>>> = OnceLock::new();

fn hotspots() -> &'static Mutex<HashMap<String, HotspotEntry>> {
    HOTSPOTS.get_or_init(|| Mutex::new(HashMap::with_capacity(64)))
}

/// Records an RT BVH build or refit call (lock-free atomic increment).
pub(crate) fn record_bvh_build(instances: u64, is_refit: bool, is_top_level: bool) {
    if is_refit {
        BVH_REFITS.fetch_add(1, Relaxed);
    } else {
        BVH_BUILDS.fetch_add(1, Relaxed);
    }
    if is_top_level {
        BVH_TLAS_BUILDS.fetch_add(1, Relaxed);
    } else {
        BVH_BLAS_BUILDS.fetch_add(1, Relaxed);
    }
    BVH_INSTANCES.fetch_add(instances, Relaxed);
}

/// Records an XMA2/APU audio voice underrun (called from `larp-hle`).
pub fn record_audio_underrun() {
    AUDIO_UNDERRUNS.fetch_add(1, Relaxed);
}

/// Records a decoded BCPack hit served from DirectStorage store (called from `larp-hle`).
pub fn record_dstorage_served(bytes: u64) {
    DSTORAGE_SERVED_HITS.fetch_add(1, Relaxed);
    DSTORAGE_SERVED_BYTES.fetch_add(bytes, Relaxed);
}

/// Records active thread placement mode (`1`=fast_soft, `2`=hard, `3`=title, `4`=free)
/// and incremental soft CPU-set / hard affinity bind counts from `larp-hle`.
pub fn record_placement(mode_code: u64, soft_binds: u64, hard_binds: u64) {
    if mode_code != 0 {
        PLACEMENT_MODE.store(mode_code, Relaxed);
    }
    if soft_binds != 0 {
        SOFT_CPUSET_BINDS.fetch_add(soft_binds, Relaxed);
    }
    if hard_binds != 0 {
        HARD_AFFINITY_BINDS.fetch_add(hard_binds, Relaxed);
    }
}

pub(crate) fn placement_mode_name() -> &'static str {
    match PLACEMENT_MODE.load(Relaxed) {
        1 => "fast_soft",
        2 => "hard",
        3 => "title",
        4 => "free",
        _ => "unset",
    }
}

pub(crate) fn placement_bind_counts() -> (u64, u64) {
    (SOFT_CPUSET_BINDS.load(Relaxed), HARD_AFFINITY_BINDS.load(Relaxed))
}

/// Records a pipeline creation/load hotspot for the end-of-session Top-10 summary.
/// Only records entries taking >= 500 us or compiled without a cached blob so the
/// map stays tiny and off the hot draw path.
pub(crate) fn record_pipeline_hotspot(name: &str, kind: &'static str, duration_us: u64, from_blob: bool) {
    if from_blob && duration_us < 500 {
        return;
    }
    let Ok(mut map) = hotspots().try_lock() else {
        return;
    };
    if let Some(entry) = map.get_mut(name) {
        entry.calls += 1;
        entry.total_us += duration_us;
        entry.max_us = entry.max_us.max(duration_us);
        entry.compiled |= !from_blob;
        return;
    }
    if map.len() >= MAX_HOTSPOT_ENTRIES {
        // Evict the smallest total_us entry only if the new entry is heavier.
        if let Some((min_key, min_us)) = map.iter().min_by_key(|(_, v)| v.total_us).map(|(k, v)| (k.clone(), v.total_us)) {
            if duration_us <= min_us {
                return;
            }
            map.remove(&min_key);
        }
    }
    map.insert(
        name.to_owned(),
        HotspotEntry {
            kind,
            calls: 1,
            total_us: duration_us,
            max_us: duration_us,
            compiled: !from_blob,
        },
    );
}

fn top_hotspots(limit: usize) -> Vec<(String, HotspotEntry)> {
    let map = hotspots().lock().unwrap_or_else(|e| e.into_inner());
    let mut items: Vec<(String, HotspotEntry)> = map.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    items.sort_by(|a, b| b.1.total_us.cmp(&a.1.total_us));
    items.truncate(limit);
    items
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PeriodicSample {
    pub fps: f64,
    pub frametime_ms: f64,
    pub cpu_prep_ms: f64,
    pub gpu_ms: f64,
    pub copy_mb: f64,
    pub draws: f64,
    pub dropped_pipelines: f64,
    pub making_pipelines: u64,
    pub vram_used_mb: u64,
    pub vram_budget_mb: u64,
    pub shared_gpu_mb: u64,
    pub null_view_hits: u64,
    pub gpu_busy_pct: Option<f64>,
    pub p99_ms: f64,
    pub longest_ms: f64,
}

enum TelemetryEvent {
    Interval {
        ts_ms: u128,
        us: u32,
        making_pipelines: u64,
        shared_gpu_mb: u64,
    },
    Periodic {
        ts_ms: u128,
        sample: PeriodicSample,
    },
}

struct IoSampler {
    last_read_bytes: u64,
    last_at: Instant,
    initialized: bool,
}

impl IoSampler {
    fn new() -> Self {
        Self { last_read_bytes: 0, last_at: Instant::now(), initialized: false }
    }

    fn read_mb_s(&mut self) -> f64 {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessIoCounters, IO_COUNTERS};
        let mut counters: IO_COUNTERS = unsafe { std::mem::zeroed() };
        // SAFETY: valid process handle and zeroed IO_COUNTERS struct.
        let ok = unsafe { GetProcessIoCounters(GetCurrentProcess(), &mut counters) };
        if ok == 0 {
            return 0.0;
        }
        let now = Instant::now();
        let bytes = counters.ReadTransferCount;
        if !self.initialized {
            self.initialized = true;
            self.last_read_bytes = bytes;
            self.last_at = now;
            return 0.0;
        }
        let dt = now.duration_since(self.last_at).as_secs_f64();
        let delta = bytes.saturating_sub(self.last_read_bytes);
        self.last_read_bytes = bytes;
        self.last_at = now;
        if dt <= 0.001 {
            0.0
        } else {
            (delta as f64 / (1024.0 * 1024.0)) / dt
        }
    }
}

#[derive(Default, Clone, Copy)]
struct DrawBucketStats {
    samples: u64,
    fps_sum: f64,
    min_fps: f64,
    cpu_prep_sum: f64,
    gpu_ms_sum: f64,
    gpu_busy_sum: f64,
    gpu_busy_samples: u64,
    gpu_bound_samples: u64,
}

impl DrawBucketStats {
    fn record(&mut self, s: &PeriodicSample) {
        if !s.fps.is_finite() || s.fps <= 0.0 {
            return;
        }
        self.samples += 1;
        self.fps_sum += s.fps;
        if self.samples == 1 || s.fps < self.min_fps {
            self.min_fps = s.fps;
        }
        if s.cpu_prep_ms.is_finite() {
            self.cpu_prep_sum += s.cpu_prep_ms;
        }
        if s.gpu_ms.is_finite() {
            self.gpu_ms_sum += s.gpu_ms;
        }
        let gpu_bound = match s.gpu_busy_pct {
            Some(pct) if pct.is_finite() => {
                self.gpu_busy_sum += pct;
                self.gpu_busy_samples += 1;
                pct >= 85.0
            }
            _ => s.gpu_ms.is_finite() && s.cpu_prep_ms.is_finite() && s.gpu_ms >= s.cpu_prep_ms * 1.5,
        };
        if gpu_bound {
            self.gpu_bound_samples += 1;
        }
    }

    fn to_json(&self) -> String {
        if self.samples == 0 {
            return "{\"samples\":0,\"avg_fps\":0.00,\"min_fps\":0.00,\"avg_cpu_prep_ms\":0.00,\"avg_gpu_ms\":0.00,\"avg_gpu_busy_pct\":0.0,\"gpu_bound_pct\":0.0}".to_owned();
        }
        let n = self.samples as f64;
        let avg_busy = if self.gpu_busy_samples > 0 {
            self.gpu_busy_sum / self.gpu_busy_samples as f64
        } else {
            0.0
        };
        let gpu_bound_pct = (self.gpu_bound_samples as f64 / n) * 100.0;
        format!(
            "{{\"samples\":{},\"avg_fps\":{:.2},\"min_fps\":{:.2},\"avg_cpu_prep_ms\":{:.2},\"avg_gpu_ms\":{:.2},\"avg_gpu_busy_pct\":{:.1},\"gpu_bound_pct\":{:.1}}}",
            self.samples,
            self.fps_sum / n,
            self.min_fps,
            self.cpu_prep_sum / n,
            self.gpu_ms_sum / n,
            avg_busy,
            gpu_bound_pct,
        )
    }
}

fn env_json_str(key: &str, default: &str) -> String {
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_owned())
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
        .collect()
}

struct SessionState {
    intervals_us: Vec<u32>,
    total_frames: u64,
    stutters_over_50ms: u64,
    fps_sum: f64,
    fps_samples: u64,
    peak_vram_mb: u64,
    peak_shared_mb: u64,
    last_null_views: u64,
    peak_draws: u64,
    total_pipeline_waits: u64,
    total_vram_spills: u64,
    total_frame_stalls: u64,
    buckets: [DrawBucketStats; 4],
    peak_gpu_temp_c: u32,
    peak_gpu_power_w: f64,
    peak_io_mb_s: f64,
}

impl SessionState {
    fn new() -> Self {
        Self {
            intervals_us: Vec::with_capacity(4096),
            total_frames: 0,
            stutters_over_50ms: 0,
            fps_sum: 0.0,
            fps_samples: 0,
            peak_vram_mb: 0,
            peak_shared_mb: 0,
            last_null_views: 0,
            peak_draws: 0,
            total_pipeline_waits: 0,
            total_vram_spills: 0,
            total_frame_stalls: 0,
            buckets: [DrawBucketStats::default(); 4],
            peak_gpu_temp_c: 0,
            peak_gpu_power_w: 0.0,
            peak_io_mb_s: 0.0,
        }
    }

    fn push_interval(&mut self, us: u32, making_pipelines: u64, shared_gpu_mb: u64) {
        self.total_frames += 1;
        if us >= STUTTER_THRESHOLD_US {
            self.stutters_over_50ms += 1;
            match classify_stall(us, making_pipelines, shared_gpu_mb) {
                "pipeline_wait" => self.total_pipeline_waits += 1,
                "vram_spill" => self.total_vram_spills += 1,
                "frame_stall" => self.total_frame_stalls += 1,
                _ => {}
            }
        }
        if self.intervals_us.len() < MAX_INTERVAL_HISTORY {
            self.intervals_us.push(us);
        } else {
            let slot = (self.total_frames as usize) % MAX_INTERVAL_HISTORY;
            self.intervals_us[slot] = us;
        }
    }

    fn push_periodic(&mut self, s: &PeriodicSample, nvml: Option<crate::nvml::NvmlSample>, io_mb_s: f64) {
        if s.draws >= 500.0 && s.fps.is_finite() && s.fps > 0.0 {
            self.fps_sum += s.fps;
            self.fps_samples += 1;
            let idx = if s.draws < 3500.0 {
                0
            } else if s.draws < 6000.0 {
                1
            } else if s.draws < 9000.0 {
                2
            } else {
                3
            };
            self.buckets[idx].record(s);
        }
        self.peak_vram_mb = self.peak_vram_mb.max(s.vram_used_mb);
        self.peak_shared_mb = self.peak_shared_mb.max(s.shared_gpu_mb);
        self.last_null_views = self.last_null_views.max(s.null_view_hits);
        self.peak_draws = self.peak_draws.max(s.draws.round().max(0.0) as u64);
        if let Some(n) = nvml {
            if let Some(t) = n.gpu_temp_c {
                self.peak_gpu_temp_c = self.peak_gpu_temp_c.max(t);
            }
            if let Some(w) = n.gpu_power_w {
                self.peak_gpu_power_w = self.peak_gpu_power_w.max(w);
            }
        }
        if io_mb_s.is_finite() {
            self.peak_io_mb_s = self.peak_io_mb_s.max(io_mb_s);
        }
    }

    fn percentile_low_fps(&self, high_quantile: f64) -> f64 {
        if self.intervals_us.is_empty() {
            return 0.0;
        }
        let mut sorted = self.intervals_us.clone();
        sorted.sort_unstable();
        let idx = ((sorted.len() - 1) as f64 * high_quantile).round() as usize;
        let us = sorted[idx.min(sorted.len() - 1)];
        if us == 0 {
            0.0
        } else {
            1_000_000.0 / f64::from(us)
        }
    }

    fn draw_bucket_label(&self) -> &'static str {
        match self.peak_draws {
            0..=1999 => "menu_or_light",
            2000..=4499 => "open_world_moderate",
            4500..=7999 => "urban_dense",
            _ => "urban_extreme",
        }
    }

    fn summary_json(&self) -> String {
        let avg_fps = if self.fps_samples > 0 {
            self.fps_sum / self.fps_samples as f64
        } else {
            0.0
        };
        let p1_low = self.percentile_low_fps(0.99);
        let p01_low = self.percentile_low_fps(0.999);
        let (lod_bands, gov_tier) = crate::cardmem::lod_band_snapshot();
        let (gfx_submits, cmp_submits, cmp_waits) = crate::queues::submits_snapshot();
        let (pack_hits, pack_misses, pack_entries) = crate::pipeline::pack::stats();
        let bvh_builds = BVH_BUILDS.load(Relaxed);
        let bvh_refits = BVH_REFITS.load(Relaxed);
        let bvh_tlas_builds = BVH_TLAS_BUILDS.load(Relaxed);
        let bvh_blas_builds = BVH_BLAS_BUILDS.load(Relaxed);
        let bvh_instances = BVH_INSTANCES.load(Relaxed);
        let audio_underruns = AUDIO_UNDERRUNS.load(Relaxed);
        let ds_hits = DSTORAGE_SERVED_HITS.load(Relaxed);
        let ds_mb = DSTORAGE_SERVED_BYTES.load(Relaxed) as f64 / (1024.0 * 1024.0);

        let caps_json = match crate::capabilities::current() {
            Some(c) => format!(
                "{{\"rt_tier\":\"{}\",\"mesh_tier\":\"{}\",\"enhanced_barriers\":{},\"dxr_1_2_ready\":{},\"ser_supported\":{},\"uma\":{},\"cache_coherent_uma\":{},\"dlssd_dll\":{},\"nvml\":{},\"async_compute\":{},\"pipeline_pack\":{},\"vram_governor\":{},\"rt_build_mode\":\"{}\",\"rt_static_fast_trace\":{},\"rt_tlas_fast_trace\":{},\"native_16bit_ops\":{}}}",
                c.raytracing_tier,
                c.mesh_shader_tier,
                c.enhanced_barriers,
                c.dxr_1_2_ready,
                c.ser_supported,
                c.uma,
                c.cache_coherent_uma,
                c.dlssd_dll_present,
                c.nvml_available,
                c.async_compute_enabled,
                c.pipeline_pack_enabled,
                c.vram_governor_enabled,
                c.rt_build_mode,
                c.rt_static_fast_trace,
                c.rt_tlas_fast_trace,
                c.native_16bit_ops,
            ),
            None => "null".to_owned(),
        };

        let (sparse_adaptive_unmaps, sparse_thrash_saved) = crate::sparse::wave1_stats();
        let (gpu_upload_promoted, gpu_upload_fallbacks, gpu_upload_live_bytes) = crate::staging::wave1_stats();
        let barriers_coalesced = crate::barriers::wave1_coalesced();
        let (copy_memo_hits, copy_memo_misses, copy_memo_range_saved) =
            crate::descriptor::host::wave2_copy_memo_stats();
        let (copy_memo_overflow_clears, copy_memo_dead_weak) =
            crate::descriptor::host::v086_copy_memo_breakdown();
        let (
            tex_miss_no_entry,
            tex_miss_other,
            tex_miss_creation,
            tex_refused_fit,
            lock_written_host,
            mip_shown_15,
        ) = crate::texevents::v086_screen_diag_stats();
        let (empty_views_staged, peak_singles_used, peak_staged_used) =
            crate::descriptor::host::wave2_descriptor_stats();
        let (layout_cache_hits, layout_cache_misses) = crate::tablefill::wave2_layout_cache_stats();
        let indirect_sig_hits = crate::draw::wave2_indirect_sig_hits();
        let (licm_hoisted, fast_math_simplified) = larp_shader::emit::opt_stats();
        let fast_shader_math = larp_shader::emit::fast_shader_math();
        let remat_moved = larp_shader::emit::remat_moved();
        let (native_f16_converted, vec_loads_coalesced) = larp_shader::emit::phase3_stats();
        let native_f16 = larp_shader::emit::native_f16_enabled();
        let placement_mode = placement_mode_name();
        let (soft_cpuset_binds, hard_affinity_binds) = placement_bind_counts();
        let (sendprep_splits, sendprep_groups, sendprep_3plus_splits) = crate::host::sendprep::wave1_stats();
        let telemetry_ecoqos = telemetry_ecoqos_enabled();
        let (
            sr_usable,
            sr_applied,
            sr_refused,
            foliage_6539_loaded,
            foliage_64ea_loaded,
            foliage_6539_applied,
            foliage_64ea_applied,
        ) = crate::shader_replace::wave2_stats();
        let (dt_eligible, dt_materialized, dt_saved_bytes) =
            crate::resource::depth_twin_savings_stats();
        let dt_saved_mb = dt_saved_bytes as f64 / (1024.0 * 1024.0);
        let (dt_live_bytes, dt_never_written) = crate::resource::depth_twin_live_stats();
        let dt_live_mb = dt_live_bytes as f64 / (1024.0 * 1024.0);
        let (stream_refusals, stream_refused_bytes) = crate::pager::refusal_stats();
        let stream_refused_mb = stream_refused_bytes as f64 / (1024.0 * 1024.0);
        let (rt_blas_compacted, rt_blas_saved_bytes) = crate::rt::compaction_stats();
        let rt_blas_saved_mb = rt_blas_saved_bytes as f64 / (1024.0 * 1024.0);
        let (upload_arenas_reused, upload_arenas_trimmed) = crate::staging::v08_upload_pool_stats();
        let (fg_hires_pacer, fg_double_present_prevented) = crate::dlssfg::v08_pacer_stats();
        let tier1_gameplay_pauses = crate::pipeline::v08_tier1_gameplay_pauses();
        let dlss_preset = crate::dlss::active_preset_name();
        let rr_active = crate::rr::asked();
        let cfg_upscaler = env_json_str("LARP_UPSCALER", "default");
        let cfg_scale = env_json_str("LARP_UPSCALER_SCALE", "default");
        let cfg_fg = env_json_str("LARP_FRAME_GENERATION", "default");
        let cfg_res = env_json_str("LARP_RESOLUTION", "default");
        let view_heap_limit = larp_shader::emit::view_heap_limit();

        let hs = top_hotspots(10);
        let hs_items: Vec<String> = hs
            .into_iter()
            .map(|(name, e)| {
                format!(
                    "{{\"name\":\"{}\",\"kind\":\"{}\",\"calls\":{},\"total_ms\":{:.2},\"max_ms\":{:.2},\"compiled\":{},\"from_blob\":{}}}",
                    name,
                    e.kind,
                    e.calls,
                    e.total_us as f64 / 1000.0,
                    e.max_us as f64 / 1000.0,
                    e.compiled,
                    !e.compiled,
                )
            })
            .collect();

        format!(
            concat!(
                "{{\n",
                "  \"build\": \"{}\",\n",
                "  \"total_frames\": {},\n",
                "  \"avg_fps\": {:.2},\n",
                "  \"p1_low_fps\": {:.2},\n",
                "  \"p01_low_fps\": {:.2},\n",
                "  \"peak_vram_mb\": {},\n",
                "  \"peak_shared_mb\": {},\n",
                "  \"peak_gpu_temp_c\": {},\n",
                "  \"peak_gpu_power_w\": {:.1},\n",
                "  \"peak_io_mb_s\": {:.1},\n",
                "  \"stutters_over_50ms\": {},\n",
                "  \"pipeline_wait_stutters\": {},\n",
                "  \"null_view_hits\": {},\n",
                "  \"peak_draws\": {},\n",
                "  \"heaviest_draw_bucket\": \"{}\",\n",
                "  \"lod_bands\": [{}, {}, {}, {}],\n",
                "  \"vram_governor_tier\": {},\n",
                "  \"bvh_builds\": {},\n",
                "  \"bvh_refits\": {},\n",
                "  \"bvh_tlas_builds\": {},\n",
                "  \"bvh_blas_builds\": {},\n",
                "  \"bvh_instances\": {},\n",
                "  \"audio_underruns\": {},\n",
                "  \"dstorage_store_hits\": {},\n",
                "  \"dstorage_store_mb\": {:.1},\n",
                "  \"queue_submits\": {{\"graphics\":{},\"compute\":{},\"compute_waits\":{}}},\n",
                "  \"pipeline_pack\": {{\"hits\":{},\"misses\":{},\"entries\":{}}},\n",
                "  \"v06_wave1\": {{\"sparse_adaptive_unmaps\":{},\"sparse_thrash_saved\":{},\"gpu_upload_promoted\":{},\"gpu_upload_fallbacks\":{},\"gpu_upload_live_mb\":{},\"barriers_coalesced\":{}}},\n",
                "  \"v06_wave2\": {{\"copy_memo_hits\":{},\"copy_memo_misses\":{},\"layout_cache_hits\":{},\"layout_cache_misses\":{},\"indirect_sig_hits\":{},\"copy_memo_range_saved\":{},\"copy_memo_overflow_clears\":{},\"copy_memo_dead_weak\":{},\"empty_views_staged\":{},\"peak_singles_used\":{},\"peak_staged_used\":{}}},\n",
                "  \"v06_wave3\": {{\"licm_hoisted\":{},\"fast_math_simplified\":{},\"fast_shader_math\":{},\"rt_skip_procedural_sites\":{}}},\n",
                "  \"v07_wave1\": {{\"placement_mode\":\"{}\",\"soft_cpuset_binds\":{},\"hard_affinity_binds\":{},\"sendprep_splits\":{},\"sendprep_groups\":{},\"sendprep_3plus_splits\":{},\"telemetry_ecoqos\":{}}},\n",
                "  \"v07_wave2\": {{\"shader_replace_usable\":{},\"shader_replace_applied\":{},\"shader_replace_refused\":{},\"foliage_6539_loaded\":{},\"foliage_64ea_loaded\":{},\"foliage_6539_applied\":{},\"foliage_64ea_applied\":{},\"depth_twin_eligible\":{},\"depth_twin_materialized\":{},\"depth_twin_saved_mb\":{:.1},\"depth_twin_live_mb\":{:.1},\"depth_twin_never_written\":{},\"stream_refusals\":{},\"stream_refused_mb\":{:.1}}},\n",
                "  \"v07_wave3\": {{\"native_f16\":{},\"native_f16_ops\":{},\"remat_moved\":{},\"vec_loads_coalesced\":{},\"rt_blas_compacted\":{},\"rt_blas_saved_mb\":{:.1}}},\n",
                "  \"v08_wave1\": {{\"upload_arenas_reused\":{},\"upload_arenas_trimmed\":{},\"fg_hires_pacer\":{},\"fg_double_present_prevented\":{},\"tier1_gameplay_pauses\":{}}},\n",
                "  \"v086_tex_diag\": {{\"tex_miss_no_entry\":{},\"tex_miss_other\":{},\"tex_miss_creation\":{},\"tex_refused_fit\":{},\"lock_written_host\":{},\"mip_shown_15\":{}}},\n",
                "  \"stall_breakdown\": {{\"pipeline_wait\":{},\"vram_spill\":{},\"frame_stall\":{}}},\n",
                "  \"draw_buckets\": {{\"light\":{},\"medium\":{},\"dense\":{},\"extreme\":{}}},\n",
                "  \"active_config\": {{\"rr_active\":{},\"upscaler\":\"{}\",\"upscaler_scale\":\"{}\",\"dlss_preset\":\"{}\",\"frame_gen\":\"{}\",\"resolution\":\"{}\",\"view_heap_limit\":{}}},\n",
                "  \"capabilities\": {},\n",
                "  \"top_hotspot_pipelines\": [{}]\n",
                "}}\n"
            ),
            BUILD_LABEL,
            self.total_frames,
            avg_fps,
            p1_low,
            p01_low,
            self.peak_vram_mb,
            self.peak_shared_mb,
            self.peak_gpu_temp_c,
            self.peak_gpu_power_w,
            self.peak_io_mb_s,
            self.stutters_over_50ms,
            self.total_pipeline_waits,
            self.last_null_views,
            self.peak_draws,
            self.draw_bucket_label(),
            lod_bands[0],
            lod_bands[1],
            lod_bands[2],
            lod_bands[3],
            gov_tier,
            bvh_builds,
            bvh_refits,
            bvh_tlas_builds,
            bvh_blas_builds,
            bvh_instances,
            audio_underruns,
            ds_hits,
            ds_mb,
            gfx_submits,
            cmp_submits,
            cmp_waits,
            pack_hits,
            pack_misses,
            pack_entries,
            sparse_adaptive_unmaps,
            sparse_thrash_saved,
            gpu_upload_promoted,
            gpu_upload_fallbacks,
            gpu_upload_live_bytes >> 20,
            barriers_coalesced,
            copy_memo_hits,
            copy_memo_misses,
            layout_cache_hits,
            layout_cache_misses,
            indirect_sig_hits,
            copy_memo_range_saved,
            copy_memo_overflow_clears,
            copy_memo_dead_weak,
            empty_views_staged,
            peak_singles_used,
            peak_staged_used,
            licm_hoisted,
            fast_math_simplified,
            fast_shader_math,
            254u32,
            placement_mode,
            soft_cpuset_binds,
            hard_affinity_binds,
            sendprep_splits,
            sendprep_groups,
            sendprep_3plus_splits,
            telemetry_ecoqos,
            sr_usable,
            sr_applied,
            sr_refused,
            foliage_6539_loaded,
            foliage_64ea_loaded,
            foliage_6539_applied,
            foliage_64ea_applied,
            dt_eligible,
            dt_materialized,
            dt_saved_mb,
            dt_live_mb,
            dt_never_written,
            stream_refusals,
            stream_refused_mb,
            native_f16,
            native_f16_converted,
            remat_moved,
            vec_loads_coalesced,
            rt_blas_compacted,
            rt_blas_saved_mb,
            upload_arenas_reused,
            upload_arenas_trimmed,
            fg_hires_pacer,
            fg_double_present_prevented,
            tier1_gameplay_pauses,
            tex_miss_no_entry,
            tex_miss_other,
            tex_miss_creation,
            tex_refused_fit,
            lock_written_host,
            mip_shown_15,
            self.total_pipeline_waits,
            self.total_vram_spills,
            self.total_frame_stalls,
            self.buckets[0].to_json(),
            self.buckets[1].to_json(),
            self.buckets[2].to_json(),
            self.buckets[3].to_json(),
            rr_active,
            cfg_upscaler,
            cfg_scale,
            dlss_preset,
            cfg_fg,
            cfg_res,
            view_heap_limit,
            caps_json,
            hs_items.join(","),
        )
    }
}

fn now_epoch_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

fn classify_stall(us: u32, making_pipelines: u64, shared_gpu_mb: u64) -> &'static str {
    if us < STUTTER_THRESHOLD_US {
        "none"
    } else if making_pipelines > 0 {
        "pipeline_wait"
    } else if shared_gpu_mb >= 1400 {
        "vram_spill"
    } else {
        "frame_stall"
    }
}

fn format_periodic_line(
    ts_ms: u128,
    s: &PeriodicSample,
    nvml: Option<crate::nvml::NvmlSample>,
    io_mb_s: f64,
) -> String {
    let busy = match s.gpu_busy_pct {
        Some(pct) if pct.is_finite() => format!("{pct:.1}"),
        _ => "null".to_owned(),
    };
    let temp = nvml.and_then(|n| n.gpu_temp_c).map_or_else(|| "null".to_owned(), |v| v.to_string());
    let power = nvml
        .and_then(|n| n.gpu_power_w)
        .map_or_else(|| "null".to_owned(), |v| format!("{v:.1}"));
    let clock = nvml.and_then(|n| n.gpu_clock_mhz).map_or_else(|| "null".to_owned(), |v| v.to_string());
    let throttle = nvml.map_or("unavailable", |n| n.gpu_throttle);
    let (lod_bands, gov_tier) = crate::cardmem::lod_band_snapshot();
    let (gfx_submits, cmp_submits, _) = crate::queues::submits_snapshot();
    let (pack_hits, pack_misses, _) = crate::pipeline::pack::stats();
    let bvh_total = BVH_BUILDS.load(Relaxed) + BVH_REFITS.load(Relaxed);
    let audio_underruns = AUDIO_UNDERRUNS.load(Relaxed);

    format!(
        concat!(
            "{{\"kind\":\"sample\",\"ts\":{},\"build\":\"{}\",",
            "\"fps\":{:.2},\"frametime_ms\":{:.2},\"cpu_prep_ms\":{:.2},\"gpu_ms\":{:.2},",
            "\"p99_ms\":{:.2},\"longest_ms\":{:.2},\"copy_mb\":{:.2},\"draws\":{:.1},",
            "\"dropped_pipelines\":{:.1},\"making_pipelines\":{},",
            "\"vram_used_mb\":{},\"vram_budget_mb\":{},\"shared_gpu_mb\":{},",
            "\"null_view_hits\":{},\"gpu_busy_pct\":{},",
            "\"gpu_temp_c\":{},\"gpu_power_w\":{},\"gpu_clock_mhz\":{},\"gpu_throttle\":\"{}\",",
            "\"io_mb_s\":{:.1},\"vram_gov_tier\":{},\"lod_bands\":[{},{},{},{}],",
            "\"bvh_ops\":{},\"audio_underruns\":{},\"gfx_submits\":{},\"cmp_submits\":{},",
            "\"pack_hits\":{},\"pack_misses\":{}}}\n"
        ),
        ts_ms,
        BUILD_LABEL,
        s.fps,
        s.frametime_ms,
        s.cpu_prep_ms,
        s.gpu_ms,
        s.p99_ms,
        s.longest_ms,
        s.copy_mb,
        s.draws,
        s.dropped_pipelines,
        s.making_pipelines,
        s.vram_used_mb,
        s.vram_budget_mb,
        s.shared_gpu_mb,
        s.null_view_hits,
        busy,
        temp,
        power,
        clock,
        throttle,
        io_mb_s,
        gov_tier,
        lod_bands[0],
        lod_bands[1],
        lod_bands[2],
        lod_bands[3],
        bvh_total,
        audio_underruns,
        gfx_submits,
        cmp_submits,
        pack_hits,
        pack_misses,
    )
}

fn format_stutter_line(ts_ms: u128, us: u32, making_pipelines: u64, shared_gpu_mb: u64) -> String {
    let cause = classify_stall(us, making_pipelines, shared_gpu_mb);
    format!(
        "{{\"kind\":\"stutter\",\"ts\":{},\"frametime_ms\":{:.2},\"making_pipelines\":{},\"shared_gpu_mb\":{},\"stall_cause\":\"{}\"}}\n",
        ts_ms,
        f64::from(us) / 1000.0,
        making_pipelines,
        shared_gpu_mb,
        cause
    )
}

fn resolve_dir() -> Option<PathBuf> {
    if let Ok(v) = std::env::var("LARP_TELEMETRY")
        && matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false")
    {
        return None;
    }
    if let Ok(dir) = std::env::var("LARP_TELEMETRY_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    if let Ok(data) = std::env::var("LARP_DATA_DIR") {
        let trimmed = data.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            return Some(p.parent().map_or(p.clone(), |parent| parent.join("logs")));
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().and_then(|p| p.parent()).map(|root| root.join("logs")))
}

fn write_summary(dir: &Path, state: &SessionState) {
    let tmp = dir.join("session_summary.json.tmp");
    let final_path = dir.join("session_summary.json");
    if fs::write(&tmp, state.summary_json()).is_ok() {
        let _ = fs::rename(&tmp, &final_path);
    }
}

fn telemetry_ecoqos_enabled() -> bool {
    !matches!(
        std::env::var("LARP_TELEMETRY_ECOQOS")
            .ok()
            .as_deref()
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("0" | "off" | "false" | "no")
    )
}

#[cfg(windows)]
fn apply_telemetry_ecoqos() {
    if !telemetry_ecoqos_enabled() {
        return;
    }
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadInformation, THREAD_POWER_THROTTLING_CURRENT_VERSION,
        THREAD_POWER_THROTTLING_EXECUTION_SPEED, THREAD_POWER_THROTTLING_STATE,
        ThreadPowerThrottling,
    };
    let state = THREAD_POWER_THROTTLING_STATE {
        Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
    };
    // SAFETY: `GetCurrentThread()` and `state` match Win32 `ThreadPowerThrottling`.
    let ok = unsafe {
        SetThreadInformation(
            GetCurrentThread(),
            ThreadPowerThrottling,
            (&raw const state).cast(),
            size_of::<THREAD_POWER_THROTTLING_STATE>() as u32,
        )
    };
    if ok == 0 {
        tracing::debug!(error = %std::io::Error::last_os_error(), "telemetry: EcoQoS hint not applied");
    }
}

#[cfg(not(windows))]
fn apply_telemetry_ecoqos() {}

fn parse_telemetry_append(raw: Option<&str>) -> bool {
    raw.map(str::trim).is_some_and(|v| {
        v.eq_ignore_ascii_case("1")
            || v.eq_ignore_ascii_case("on")
            || v.eq_ignore_ascii_case("true")
            || v.eq_ignore_ascii_case("yes")
    })
}

/// Opens `telemetry.jsonl` for the current session. When `append_mode` is
/// false (default, `LARP_TELEMETRY_APPEND` unset/0), a non-empty existing
/// `telemetry.jsonl` is rotated to `telemetry.prev.jsonl` and a fresh
/// truncated file is created.
fn open_session_jsonl(dir: &Path, append_mode: bool) -> std::io::Result<fs::File> {
    let jsonl_path = dir.join("telemetry.jsonl");
    if append_mode {
        return OpenOptions::new().create(true).append(true).open(&jsonl_path);
    }
    if fs::metadata(&jsonl_path).is_ok_and(|m| m.len() > 0) {
        let prev_path = dir.join("telemetry.prev.jsonl");
        let _ = fs::remove_file(&prev_path);
        let _ = fs::rename(&jsonl_path, &prev_path);
    }
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&jsonl_path)
}

fn sender() -> Option<&'static SyncSender<TelemetryEvent>> {
    if cfg!(test) {
        return None;
    }
    static TX: OnceLock<Option<SyncSender<TelemetryEvent>>> = OnceLock::new();
    TX.get_or_init(|| {
        let dir = resolve_dir()?;
        if fs::create_dir_all(&dir).is_err() {
            return None;
        }
        let append_mode = parse_telemetry_append(std::env::var("LARP_TELEMETRY_APPEND").ok().as_deref());
        let file = open_session_jsonl(&dir, append_mode).ok()?;
        let (tx, rx) = mpsc::sync_channel::<TelemetryEvent>(2048);
        let dir_for_thread = dir.clone();
        let spawn = thread::Builder::new().name("larp-telemetry".into()).spawn(move || {
            crate::host::background_thread();
            apply_telemetry_ecoqos();
            let mut writer = BufWriter::with_capacity(16 * 1024, file);
            let mut state = SessionState::new();
            let mut io_sampler = IoSampler::new();
            let mut periodic_since_summary: u32 = 0;

            while let Ok(ev) = rx.recv() {
                match ev {
                    TelemetryEvent::Interval { ts_ms, us, making_pipelines, shared_gpu_mb } => {
                        state.push_interval(us, making_pipelines, shared_gpu_mb);
                        if us >= STUTTER_THRESHOLD_US {
                            let _ = writer.write_all(
                                format_stutter_line(ts_ms, us, making_pipelines, shared_gpu_mb).as_bytes(),
                            );
                        }
                    }
                    TelemetryEvent::Periodic { ts_ms, sample } => {
                        let nvml_sample = crate::nvml::sample();
                        let io_mb_s = io_sampler.read_mb_s();
                        state.push_periodic(&sample, nvml_sample, io_mb_s);
                        let _ = writer.write_all(
                            format_periodic_line(ts_ms, &sample, nvml_sample, io_mb_s).as_bytes(),
                        );
                        let _ = writer.flush();
                        periodic_since_summary += 1;
                        if periodic_since_summary >= 2 {
                            periodic_since_summary = 0;
                            write_summary(&dir_for_thread, &state);
                        }
                    }
                }
            }
            let _ = writer.flush();
            write_summary(&dir_for_thread, &state);
        });
        match spawn {
            Ok(_) => {
                tracing::info!(dir = %dir.display(), build = BUILD_LABEL, "telemetry v0.7: active (NVML + I/O + 8 profilers + EcoQoS)");
                Some(tx)
            }
            Err(_) => None,
        }
    })
    .as_ref()
}

/// Records one presented frame interval (`us`) without blocking or allocating.
pub(crate) fn record_frame_interval(us: u32, making_pipelines: u64, shared_gpu_mb: u64) {
    if let Some(tx) = sender() {
        let _ = tx.try_send(TelemetryEvent::Interval {
            ts_ms: now_epoch_ms(),
            us,
            making_pipelines,
            shared_gpu_mb,
        });
    }
}

/// Records a 5-second periodic sample without blocking the render thread.
pub(crate) fn record_periodic(sample: PeriodicSample) {
    if let Some(tx) = sender() {
        let _ = tx.try_send(TelemetryEvent::Periodic {
            ts_ms: now_epoch_ms(),
            sample,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_valid_jsonl_and_summary() {
        let mut st = SessionState::new();
        for _ in 0..93 {
            st.push_interval(25_000, 0, 0);
        }
        for _ in 0..5 {
            st.push_interval(80_000, 2, 0);
        }
        st.push_interval(70_000, 0, 1600);
        st.push_interval(65_000, 0, 200);
        let sample = PeriodicSample {
            fps: 39.5,
            frametime_ms: 25.3,
            cpu_prep_ms: 3.1,
            gpu_ms: 21.4,
            copy_mb: 12.5,
            draws: 4800.0,
            dropped_pipelines: 0.0,
            making_pipelines: 0,
            vram_used_mb: 5800,
            vram_budget_mb: 6400,
            shared_gpu_mb: 0,
            null_view_hits: 0,
            gpu_busy_pct: Some(92.4),
            p99_ms: 31.2,
            longest_ms: 80.0,
        };
        let nvml = Some(crate::nvml::NvmlSample {
            gpu_temp_c: Some(74),
            gpu_power_w: Some(95.2),
            gpu_clock_mhz: Some(2415),
            gpu_throttle: "none",
        });
        record_bvh_build(120, false, true);
        record_bvh_build(40, false, false);
        record_placement(1, 3, 0);
        record_pipeline_hotspot("deadbeef1234", "compute", 14_200, false);
        st.push_periodic(&sample, nvml, 48.5);
        let line = format_periodic_line(1_700_000_000_000, &sample, nvml, 48.5);
        assert!(line.contains("\"kind\":\"sample\""));
        assert!(line.contains("\"build\":\"Larp-Antigravity-0.8.0\""));
        assert!(line.contains("\"gpu_temp_c\":74"));
        assert!(line.contains("\"gpu_power_w\":95.2"));
        assert!(line.contains("\"io_mb_s\":48.5"));
        let stutter = format_stutter_line(1_700_000_000_000, 80_000, 2, 0);
        assert!(stutter.contains("\"stall_cause\":\"pipeline_wait\""));
        let summary = st.summary_json();
        assert!(summary.contains("\"stutters_over_50ms\": 7"));
        assert!(summary.contains("\"pipeline_wait_stutters\": 5"));
        assert!(summary.contains("\"stall_breakdown\": {\"pipeline_wait\":5,\"vram_spill\":1,\"frame_stall\":1}"));
        assert!(summary.contains("\"v07_wave2\": {"));
        assert!(summary.contains("\"foliage_6539_loaded\":"));
        assert!(summary.contains("\"depth_twin_saved_mb\":"));
        assert!(summary.contains("\"depth_twin_live_mb\":"));
        assert!(summary.contains("\"depth_twin_never_written\":"));
        assert!(summary.contains("\"stream_refusals\":"));
        assert!(summary.contains("\"stream_refused_mb\":"));
        assert!(summary.contains("\"v07_wave3\": {"));
        assert!(summary.contains("\"native_f16\":"));
        assert!(summary.contains("\"native_f16_ops\":"));
        assert!(summary.contains("\"remat_moved\":"));
        assert!(summary.contains("\"vec_loads_coalesced\":"));
        assert!(summary.contains("\"rt_blas_compacted\":"));
        assert!(summary.contains("\"rt_blas_saved_mb\":"));
        assert!(summary.contains("\"v08_wave1\": {"));
        assert!(summary.contains("\"upload_arenas_reused\":"));
        assert!(summary.contains("\"upload_arenas_trimmed\":"));
        assert!(summary.contains("\"fg_hires_pacer\":"));
        assert!(summary.contains("\"fg_double_present_prevented\":"));
        assert!(summary.contains("\"tier1_gameplay_pauses\":"));
        assert!(summary.contains("\"dlss_preset\":\""));
        assert!(summary.contains("\"draw_buckets\": {"));
        assert!(summary.contains("\"medium\":{\"samples\":1,\"avg_fps\":39.50"));
        assert!(summary.contains("\"gpu_bound_pct\":100.0"));
        assert!(summary.contains("\"active_config\": {\"rr_active\":"));
        assert!(summary.contains("\"heaviest_draw_bucket\": \"urban_dense\""));
        assert!(summary.contains("\"peak_gpu_temp_c\": 74"));
        assert!(summary.contains("\"bvh_tlas_builds\":"));
        assert!(summary.contains("\"bvh_blas_builds\":"));
        assert!(summary.contains("\"v06_wave1\": {"));
        assert!(summary.contains("\"v06_wave2\": {"));
        assert!(summary.contains("\"copy_memo_range_saved\":"));
        assert!(summary.contains("\"empty_views_staged\":"));
        assert!(summary.contains("\"peak_singles_used\":"));
        assert!(summary.contains("\"peak_staged_used\":"));
        assert!(summary.contains("\"v06_wave3\": {"));
        assert!(summary.contains("\"v07_wave1\": {"));
        assert!(summary.contains("\"placement_mode\":\"fast_soft\""));
        assert!(summary.contains("\"soft_cpuset_binds\":"));
        assert!(summary.contains("\"hard_affinity_binds\":"));
        assert!(summary.contains("\"sendprep_splits\":"));
        assert!(summary.contains("\"sendprep_groups\":"));
        assert!(summary.contains("\"sendprep_3plus_splits\":"));
        assert!(summary.contains("\"telemetry_ecoqos\":"));
        assert!(summary.contains("\"top_hotspot_pipelines\": [{\"name\":\"deadbeef1234\""));
        assert!(summary.contains("\"from_blob\":false"));
    }

    #[test]
    fn open_session_jsonl_rotates_non_empty_file_and_honors_append_flag() {
        assert!(!parse_telemetry_append(None));
        assert!(!parse_telemetry_append(Some("0")));
        assert!(!parse_telemetry_append(Some("off")));
        assert!(!parse_telemetry_append(Some("false")));
        assert!(parse_telemetry_append(Some("1")));
        assert!(parse_telemetry_append(Some("on")));
        assert!(parse_telemetry_append(Some("TRUE")));
        assert!(parse_telemetry_append(Some(" yes ")));

        let unique = format!(
            "larp_telemetry_rotate_test_{}_{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        fs::create_dir_all(&dir).expect("create temp test dir");

        let jsonl = dir.join("telemetry.jsonl");
        let prev = dir.join("telemetry.prev.jsonl");

        // Seed non-empty session 1 content.
        fs::write(&jsonl, "{\"session\":1}\n").expect("seed session 1");

        // Default mode (append=false): rotates to telemetry.prev.jsonl and starts fresh empty file.
        {
            let mut f = open_session_jsonl(&dir, false).expect("open rotated file");
            assert_eq!(fs::read_to_string(&prev).expect("read prev"), "{\"session\":1}\n");
            assert_eq!(fs::metadata(&jsonl).expect("meta fresh").len(), 0);
            f.write_all(b"{\"session\":2}\n").expect("write session 2");
        }
        assert_eq!(fs::read_to_string(&jsonl).expect("read session 2"), "{\"session\":2}\n");

        // Append mode (append=true): keeps existing content and appends without rotating.
        {
            let mut f = open_session_jsonl(&dir, true).expect("open append file");
            f.write_all(b"{\"session\":3}\n").expect("append session 3");
        }
        assert_eq!(
            fs::read_to_string(&jsonl).expect("read appended"),
            "{\"session\":2}\n{\"session\":3}\n"
        );
        assert_eq!(fs::read_to_string(&prev).expect("prev unchanged"), "{\"session\":1}\n");

        let _ = fs::remove_dir_all(&dir);
    }
}
