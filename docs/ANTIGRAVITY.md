# Larp - Antigravity

**This repository contains source code only — no game files, binaries, keys, secrets, or commercial assets.**

## Overview
`Larp - Antigravity` is an open-source fork of [`larpcity/larp`](https://github.com/larpcity/larp), designed to study performance telemetry, shader optimization, and memory management within the D3D12 compatibility layer. This fork is licensed under **GPL-3.0-or-later** (see [`LICENSE`](../LICENSE)).

## Version Archive (Branches & Tags for Study & Rollback)

### `v0.1` (Branch: `antigravity-v0.1`, Tag: `v0.1`)
- **Base Commit:** `ed3d31d` (post-`v1.1.12`)
- **Key Modifications:**
  - PR `#432`: Exact `wave32` tiled shadow & hair shader lowering.
  - PR `#1537`: Lock-free `bufobj.rs` per-heap bounds fast path & zero-`Arc` `in_one`.
  - `crates/larp-gpu/src/telemetry.rs`: Zero-overhead telemetry module (`Larp-Antigravity-0.1.0`).
- **Checkout / Rollback:**
  ```bash
  git checkout v0.1
  ```

### `v0.2` (Branch: `antigravity-v0.2`, Tag: `v0.2`)
- **Base Commit:** Rebased onto `larpcity/larp` CNF `main` @ `5807999` (242 upstream commits post-`v1.1.12`), including:
  - PR `#1858`: Deterministic Windows NVIDIA static sampler ordering (permanent square-shadow fix across restarts).
  - PR `#1450`: WDDM 4-tier VRAM residency priorities (`residency.rs`).
  - PR `#1717`: Shared 16 MiB slab allocator for small GPU-owned host copies (`ownedslab.rs`).
  - PR `#2100`: `mimalloc` v3 global allocator.
  - PR `#2007`: `warm-manifest-v1.bin` pipeline warm manifest, seeded catalog index, cached root signatures, and worker priority boosts.
  - PR `#1448`: Zero-alloc `execute_own` fast path & redundant backbuffer barrier removal.
  - PR `#2233`: 27% (`wave32`) / 34% (`wave64`) faster bit-exact shader translation.
  - PR `#1691`: Wave32 reflection/probe fixes.
- **Custom Additions:**
  - `crates/larp-gpu/src/telemetry.rs`: Zero-overhead telemetry module (`Larp-Antigravity-0.2.0`), wired safely via `host_if_initialized()` and `cfg!(test)` isolation.
- **Checkout / Rollback:**
  ```bash
  git checkout v0.2
  ```

### `v0.3` (Branch: `antigravity-v0.3`, Tag: `v0.3`)
- **Base Commit:** Rebased onto `larpcity/larp` CNF `v1.2.4` @ `709f863` (**10 upstream commits above `v0.2`**, **`Cache: NONE`** — zero shader/pipeline cache invalidation when upgrading from `v0.2`), including:
  - PR `#1230` (`d964563`): Skip submitting untouched empty command lists.
  - PR `#1557` (`54bf91a`): Deduplicate redundant fixed-function state calls & avoid unnecessary depth-bounds `QueryInterface` (`QI`) calls.
  - PR `#2537` (`7d92e86`): Fix big-block allocator reallocation entry handling.
  - PR `#2761` (`de9b7f4`), `#1453` (`4541604`), `#2288` (`709f863`): Stability, copy-stat, and fence refinements.
- **Custom Additions & Tuning Presets:**
  - `crates/larp-gpu/src/telemetry.rs`: Zero-overhead telemetry module (`Larp-Antigravity-0.3.0`), wired safely via `host_if_initialized()` and `cfg!(test)` isolation.
  - **Pause/Map/Settings Streaming Starvation Fix (`#846` / `#2026`):** Raised recommended `--stream-budget` from `2200` MB to `2800` MB with `LARP_KEPT_MIPS_MB=512` (restoring default preload thread count for 16 GB RAM systems) to eliminate pager refusal loops when opening Pause/Map/Settings.
  - **8 GB RTX 4060 Balanced 60-FPS Preset (`docs/presets/`):**
    - [`docs/presets/rtx4060-8gb-balanced-settings.ini`](presets/rtx4060-8gb-balanced-settings.ini): Balanced CPU draw-call & GPU shader load preset (`1920x1080` + DLSS Quality `1280x720` internal + DLSS FG 2x + Reflex Boost; `lod_scale=0.5`, `grass_lod=0.5`, `small_cull_threshold=2`, `vehicle_hd_count=2`, `bvh_quality=low`, `volumetrics_quality=low`, `water_reflection_res=512x256`). Intentionally keeps `global_illumination_quality = default` and `lighting_quality = default` to avoid upstream `#2627` shimmering, and uses exact `16:9` multiples (`1280x720`) with `upscaler_sharpening = off` to mitigate night-time haloing (`#1816`).
    - [`docs/presets/americaslauncher-v0.3-nvidia.json`](presets/americaslauncher-v0.3-nvidia.json): Ready-to-use AmericasLauncher runner configuration template (replace `<RUNNER_DIR>` with your extracted runner folder).
- **Checkout / Rollback:**
  ```bash
  git checkout v0.3
  ```

### `v0.4` (Branch: `antigravity-v0.4`, Tag: `v0.4`)
- **Base Commit:** Built cleanly atop `v0.3` (`larpcity/larp` CNF `v1.2.4` @ `709f863`, **`Cache: NONE`** — zero shader/pipeline cache invalidation when upgrading from `v0.2`/`v0.3`).
- **Blueprint Realization (All 6 Remaining Architecture Items):**
  - **True Async Compute Queue (`LARP_ASYNC_COMPUTE=1`, opt-in):** Dedicated hardware `D3D12_COMMAND_LIST_TYPE_COMPUTE` queue (`queues.rs`), separate compute command allocators (`allocators.rs`) & idle compute list pool (`list.rs`), plus automatic D3D12 enhanced barrier sanitization (`barriers.rs`) stripping graphics-only sync/access/layout states.
  - **Single Memory-Mapped Pipeline Pack (`pipelines.lib`, `LARP_PIPELINE_PACK=1` default ON):** Win32 `CreateFileMappingW`/`MapViewOfFile` (`pipeline/pack.rs`) providing O(1) zero-syscall reads with BLAKE3-16 validation, crash-safe append-only writes, and automatic background migration from legacy loose `.blob` files.
  - **Adaptive Per-Distance 8 GB VRAM Mip Governor (`LARP_VRAM_GOVERNOR=1` default ON):** Hooks camera-distance `stream_band` (`cardmem.rs` + `apps/larp/src/hooks.rs`) with 4-tier VRAM pressure + 128 MiB hysteresis — keeps nearest textures (`band 3`) sharp in Comfort/Warm tiers while shedding distant mips first to prevent Shared RAM spill.
  - **HDR NaN/Inf/Negative Sanitizer (`NIS_Scaler.h`):** Guards `NIS_HDR_MODE_LINEAR` against non-finite/negative night water-edge pixels (`#1816`/`#577` mitigation).
  - **Telemetry v0.4 (`Larp-Antigravity-0.4.0`):** Dynamic `nvml.dll` sensors (`nvml.rs`: temp/power/clock/throttle), Win32 `GetProcessIoCounters` disk `io_mb_s`, LOD band distribution, BVH build/refit counts, XMA audio underruns, DirectStorage store throughput, queue submit stats, and Top-10 hotspot pipelines in `session_summary.json`.
  - **Hardware Capability Probe (`capabilities.rs`) & RT Build Mode (`LARP_RT_BUILD_MODE`):** Live D3D12 feature checks (Raytracing Tier, Mesh Shader Tier, Enhanced Barriers, `nvngx_dlssd.dll`, NVML) + opt-in RT build hints (`default` | `fast_trace` | `fast_build`). *(Honest scope note: Full DLSS-RR G-Buffer hijack, SER `NvHitObject`, and OMM alpha-micromap baking remain long-term v2.0 research requiring proprietary render-graph reverse engineering.)*
- **Checkout / Rollback:**
  ```bash
  git checkout v0.4
  ```

### `v0.5` (Branch: `antigravity-v0.5`, Tag: `v0.5`)
- **Base Commit:** Built atop `v0.4` (`larpcity/larp` CNF `v1.2.4` @ `709f863`, **`Cache: FULL 1×`** — triggers one automatic shader/pipeline cache rebuild on first launch due to `PR #2811`, `PR #2187`, and `PR #3251`).
- **Permanent Interior Black-Flicker Fix (Fase 5.2 — `#433` / `#1938` / `#2637`):**
  - **PR `#2811` (Primary Fix):** Adds a host-supplied dynamic-zero dword (`USER_ZERO`) to every graphics-stage user-data row read on Windows NVIDIA hosts, eliminating NVIDIA's stale constant `cbufferLoadLegacy` mesh-shader pixel pipeline bug with **zero FPS loss**.
  - **PR `#2187` (`slotfree` + `t255` `SFENCE` Guard):** Holds freed buffer and non-registry view slots in `slotfree` until GPU work completes, preserves null descriptor kinds, writes `SLOT_STRIDE_CBV` to `t255`, guards `ResourceHeap` buffer loads against null/texture slots, and orders write-combined stores with hardware `SFENCE` (`wc_store_fence`).
  - **PR `#3196` & `#3033`:** Converts lingering sampler records in recycled view heaps to null views (fixes AMD `amdxc64.dll` fault) and retains `FenceRef` across `Held`/`Late` fence waits & signals (prevents fence UAF).
  - **PR `#2665` (`LARP_SETTLE_AT_PRESENT=0`):** Opt-in safety fallback settling flights at present (default OFF / 0 overhead, listed in `RUNTIME_ONLY` so toggling preserves the warm manifest).
  - **PR `#3251` (SSR 4×4 Square Fix):** Reciprocal rounding correction (`v_rcp_f32`) so SSR reflections stop quantizing into 4×4 squares.
- **Visual Clarity, Ray Tracing, CPU/GPU Overlap & 8 GB VRAM Stability (Fase 5.1 + 5.1-r2):**
  - **Opt-in DLSS Ray Reconstruction (`LARP_RR=1`, `PR #930` + anti-`#2561` clamp):** Full `NGX_FEATURE_SUPER_SAMPLING_DENOISING` integration with G-buffer MRT extraction, synthetic HDR reactive mask, and specular `f0sq` / hit-distance clamps (requires `bin/dlss/nvngx_dlssd.dll`).
  - **PR `#2814` Split BVH Build (`LARP_RT_STATIC_FAST_TRACE=1`):** Upgrades static non-updateable BLASes to `PREFER_FAST_TRACE` while keeping dynamic TLAS and updateable/refit BLASes on `PREFER_FAST_BUILD` for faster foliage/urban frames.
  - **Hybrid BCPack AVX2 SIMD (`PR #1881`) & DirectStorage Scratch Reuse (`PR #1544`):** Faster asset streaming decompression with reduced allocation churn.
  - **CPU-GPU Overlap & Descriptor Throughput (`PR #2606`, `#3043`, `#3326`, `#2640`, `#1864`, `#2478`, `#1209`):** Draw scratch reuse & bind early-exit, zero-clone `ExecuteIndirect`, `sendprep.rs` CPU-GPU overlap, and O(ended) descriptor slot sweeping (safely gated with `slotfree`).
  - **Anti-Outline & Exact 16:9 Grid (`PR #1416`, `LARP_CLEAN_RENDER_GRID=1`, visibility-buffer NaN fixes):** IEEE-754 `asuint` NaN sanitizer in `NIS_Scaler.h` + `dlss.rs` scalar sanitizer, visibility-buffer NaN fixes (`b96880482a17f632`, `c4183d3cbee28e8e`), and exact 16:9 render grid (`1024×576` Balanced) eliminating sunset purple/blue water-edge halos (`#1269`/`#1816`).
  - **WDDM-Aware Shared-Spill VRAM Governor v0.5 & AMD 4 GiB Guard (`f5642cc`):** Accounts for Windows ~1 GB `NON_LOCAL` baseline (`UPLOAD`/`READBACK`) in `cardmem.rs`/`mips.rs`/`telemetry.rs`, auto-evicts kept mips under real spill, adds `byteviews.rs` 4 GiB saturation & null SRV guard, full NVML throttle bitmask decode, and DXR 1.2 + SER probe.
- **PC Keyboard & Mouse Controls (`5e7f1b6`):**
  - Classic PC `controls.ini` profile with `R = right_stick_drag` (trunk/car-theft puzzle drag) and configurable **4.5 s** camera auto-center idle hold (`LARP_VEHICLE_AUTO_CENTER=auto`, `LARP_VEHICLE_AUTO_CENTER_DELAY=4.5`) for both vehicles and on-foot (`F8` cycle).
- **Updated `v0.5` 60-FPS Cap Presets (`docs/presets/`):**
  - [`docs/presets/americaslauncher-v0.5-nvidia.json`](presets/americaslauncher-v0.5-nvidia.json) & [`docs/presets/americaslauncher-v0.5-amd.json`](presets/americaslauncher-v0.5-amd.json) (`LARP_FRAME_RATE=60`, `LARP_UPSCALER_SCALE=balanced`, `LARP_CLEAN_RENDER_GRID=1`, `LARP_RT_STATIC_FAST_TRACE=1`, `LARP_SETTLE_AT_PRESENT=0`).
- **Telemetry:** `Larp-Antigravity-0.5.0`.
- **Checkout / Rollback:**
  ```bash
  git checkout v0.5
  ```

### `v0.6` (Branch: `antigravity-v0.6`, Tag: `v0.6.0`)
- **Base Commit:** Built cleanly atop `v0.5` (`24a37e5`) across three measured engineering waves plus a 2× shader-compile accelerator (**`Cache: FULL 1×`** when upgrading from `v0.5`, triggering one automatic cache rebuild; **`Cache: NONE`** from `v0.6-rc3`).
- **Wave 1 — 8 GB Memory & Barrier Foundation:**
  - **Adaptive Sparse-Tile Eviction & Anti-Thrashing (`sparse.rs`, `cardmem.rs`, `LARP_ADAPTIVE_EVICT=1`):** Scales idle tile eviction thresholds (`2.0s / 1.0s / 0.75s / 0.50s`) and batch caps (`64` / `128`) dynamically from the VRAM Governor tier with hysteresis protection (`3.0s` normal, `1.0s` emergency) to eliminate tile thrashing and VRAM spillover stutters (`0` `vram_spill` events).
  - **Budget-Capped `GPU_UPLOAD` / ReBAR Staging Rings (`staging.rs`, `shadow.rs`, `LARP_GPU_UPLOAD_RINGS=1`, `LARP_GPU_UPLOAD_BUDGET_MB=64`):** RAII `GpuUploadLease` with a hard 64 MiB VRAM cap on 8 GB cards and automatic Tier ≥ 2 pressure fallback to prevent Shared RAM spillover.
  - **Zero-Alloc Enhanced Global Barrier Coalescing (`barriers.rs`, `LARP_BARRIER_BATCH=1`):** In-place deduplication and compatible same-sync coalescing in `barriers::title_groups` (validated against D3D12 `global_takes()`), eliminating tens of millions of redundant global barriers per session.
- **Wave 2 — Dense-City CPU Throughput & Descriptor Caching:**
  - **256-Slot `CopyMemo` & Thread-Local Immutable `LayoutCache` (`descriptor/host.rs`, `tablefill.rs`, `LARP_COPY_MEMO=1`, `LARP_DESC_DIRTY_CACHE=1`):** Cuts CPU draw-call preparation overhead with ~89% layout cache hit rate and ~61% copy memo hit rate across 10k+ draws/frame, while strictly preserving `PR #2811` and `PR #2187` invariants.
  - **Single-Pass MTF Indirect Signature Cache (`draw.rs`):** Move-to-front TLS `with_host_signature` eliminating duplicate lookups across hundreds of millions of indirect draws.
  - **True-UMA Hardware Probe (`capabilities.rs`):** Queries `D3D12_FEATURE_ARCHITECTURE1` (`uma` / `cache_coherent_uma`).
- **Wave 3 — Shader Compiler Passes, Hardware RT Triangle Fast Path & 2× Compile Speedup:**
  - **Uniformity-Aware LICM (`larp-shader/src/emit/bitcode/opt.rs`, `LICM=128`):** Natural-loop detection (innermost-first) hoisting pure operations and immutable host-table reads (`SLOT_TABLES`/`SLOT_SHIFTS`/`SLOT_STRIDES`) into unique unconditional preheaders (`Term::Br`) with zero speculation and strict `Effect::Lanes`/`Effect::Writes` exclusion.
  - **Opt-In Scoped Fast-Math (`LARP_FAST_SHADER_MATH=1`, `FAST_MATH=256`, `by_hash.rs`):** Finite float folding, safe algebraic identities, IEEE-exact power-of-two `fdiv → fmul`, and commutative float CSE with a hardcoded denylist protecting `PR #3251` SSR (`0x7168dd781ca7efb9`) and `PR #1416` visibility-buffer shaders (`0xb96880482a17f632`, `0xc4183d3cbee28e8e`), never altering `v_rcp_f32` (`1.0 / x`).
  - **Hardware Triangle-Only `RayQuery` Fast Path (254 Sites / 49 RT Shaders) & Shadow-Ray Load Dedup (`shaders/replace/`):** Upgrades all 254 missing `RayQuery<...>` sites (including all 5 `CS_TraceShadowRays` passes via `trace_shadow_rays.hlsli`) with `RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES` (since `rt.rs` enforces triangles-only BLASes) and removes a redundant global VRAM + `view_shifts` load inside the hot shadow-ray foliage candidate loop.
  - **2× Menu Shader-Compile Accelerator (`pipeline/make.rs`, `shader_cache.rs`, `pipeline/pack.rs`, `opt.rs`):** 8 burst menu-hold workers on 16 GB PCs protected by a 2.5 GiB live Windows `SystemCommit` throttle + `THREAD_PRIORITY_NORMAL` during menu hold (`LARP_PIPELINE_HOLD_PRIORITY=normal`, scheduling onto Intel 12th Gen+ P-Cores), zero-reread cold shader cache, lock-free BLAKE3 single-write `pipelines.lib` appends, and reused `dominator_tree` with acyclic fast-skip in `opt.rs`.
- **Verified Live Playtest Gains (RTX 4060 Laptop 8 GB / i7-12650H / 16 GB RAM, 0 Crashes):**
  - **Same-Density FPS vs `v0.5` → `v0.6`:** Light areas (`~2,200 draws`): `~24 → 29.58 FPS` (`30–38 FPS` in open stretches), Dense City (`~7,540 draws`): `~18 → 22.31 FPS`; `0.1% Low`: `7.03 → 10.07 FPS` (`+43%`); stutter ratio reduced by >65%; `0` `vram_spill` stutters; `pipeline_wait` stutters `443 → 6`.
  - **Thermal & Power Efficiency:** Peak GPU temperature dropped **`87 °C → 79 °C`** (`-8 °C`; up to `-13.9 °C` in light areas) while average GPU power dropped (`67.8 W → 62.5 W`) at higher boost clocks (`2,517 MHz`) and lower VRAM tier (`Tier 1 Warm`).
- **Telemetry:** `Larp-Antigravity-0.6.0` (with `"v06_wave1"`, `"v06_wave2"`, `"v06_wave3"` JSON blocks).
- **Checkout / Rollback:**
  ```bash
  git checkout v0.6.0
  ```

### `v0.7` (Branch: `antigravity-v0.7` & `main`, Tag: `v0.7.0` / `v0.7`)
- **Base Commit:** Built cleanly atop `v0.6.0` (`f0d58ce`) across **3 Core Phases (Fase 1–3)** and **3 Post-Audit Hardening & Performance Waves (Gelombang 1–3)** (**`Cache: FULL 1×`** only when upgrading from `v0.6.0` due to `v0.7` shader IR passes and `.pixel.quad` folder identity; **`Cache: ZERO REBUILD`** across internal `v0.7` updates):
- **Core Phase 1 — Runtime Scheduler, Nsight Guard, Depth UAV Lazy Backing & Preset (`d726247`, `9937c73`):**
  - **Hybrid-CPU Thread Placement (`placement.rs`):** Automatic `fast_soft` P-Core / L3-cache affinity for command-preparation, placement, and worker threads on Intel hybrid CPUs (e.g. i7-12650H).
  - **Multi-Group `sendprep` Overlap (`sendprep.rs`):** Splits command recording dynamically across worker groups for parallel CPU preparation.
  - **Nsight Lazy-Capture Guard (`nsight.rs`, `manifest.rs`):** Avoids forced shader/pipeline recompilation overhead when GPU profiler hooks are inactive.
  - **Lazy Depth Twin / UAV Backing (`resource.rs`) & Split RT Diagnostics (`rt.rs`):** Defers shadow/depth twin allocation until written by a UAV (`depth_twin_eligible/materialized/live_mb/never_written`) and expands RT fast-trace/compaction telemetry.
  - **Ultra-Smooth Preset:** Added `docs/presets/rtx4060-8gb-ultrasmooth-settings.ini` (`--card-budget 6600`, `--stream-budget 2950`).
- **Core Phase 2 — Foliage Alpha Early Quad-Kill (`22dd531`, `7bcd904`):**
  - **`6539386abadf88c7.pixel.hlsl` & `64ea0f3428db6a24.pixel.hlsl` + `foliage_alpha_pixel_common.hlsli`:** Profile-guided early quad-kill via SM 6.0 `QuadReadLaneAt` and BAB load optimization cutting heavy foliage fragment work, accompanied by `v07_wave2`, `draw_buckets`, `stall_breakdown`, `active_config`, and `native_16bit_ops` telemetry.
- **Core Phase 3 — Compiler IR Optimizations (`40f623d`, `d67e743`):**
  - **Native `f16` Narrowing (`#3299`, `lower.rs`, `shader.rs`):** Lowers eligible 16-bit half-precision operations cleanly to native DXIL `f16` instructions when supported (`capabilities.native_16bit_ops = true`), keeping 65520 overflow-tie guards and dead half-SFI0 cleanup intact.
  - **Bounded Rematerialization & Vectorized `rawBufferLoad` (`opt.rs`, `lower.rs`):** Reduces live register pressure and coalesces adjacent scalar raw buffer loads into vectorized loads (`vec_loads_coalesced`, `remat_moved`).
- **Wave 1 — 8 GB VRAM Fragmentation, ReBAR Budget, Sparse Backoff & Pager Floor (`1a87d13`, `4248727`):**
  - **32 MiB `texheap` + `D3D12MA MIN_MEMORY` (`texheap.rs`, `d3d12ma/shim.cpp`, `heaps.rs`):** Shrinks texture heap granularity and enables D3D12MA minimal-memory placement strategy to reduce VRAM fragmentation.
  - **64 MiB Sparse Heaps & Tier ≥ 2 Immediate Empty Release (`sparse.rs`):** Adds 4-queue S3-FIFO sparse-tile backoff (`2s / 2s / 1.5s / 1.0s`) and immediate release of empty heaps under Tier ≥ 2 pressure (`sparse_thrash_saved`).
  - **Progressive Kept-Mip Cap (`mips.rs`) & ReBAR `GPU_UPLOAD` Guard (`staging.rs`):** Progressively scales kept-mip caps (`256 → 128 → 32 → 0 MiB` by governor tier) and gates `GPU_UPLOAD` promotion on real target headroom + `64 MiB` cap.
  - **Pager Small-Category Floor (`pager.rs`):** Protects `<= 32 MiB` streaming categories and uses lock-free yield backoff against streaming thrash.
- **Wave 2 — `CopyMemo`, `LayoutCache`, Empty Views & Log Hygiene (`8fe4ca4`):**
  - **4-Way Range-Aware `CopyMemo` & 2-Way `LayoutCache` (`descriptor/host.rs`, `tablefill.rs`):** Tracks byte ranges in `CopyMemo` (`copy_memo_range_saved`) and boosts `LayoutCache` hit rate (`93.85%+`), cutting dense-city `cpu_prep_ms` by ~15.5%.
  - **Stageable Empty Buffer Views (`descriptor/host.rs`, `descriptor/stage.rs`):** Stages `count == 0` raw/structured/typed buffer views as GBV-legal null views once instead of repeating `REFUSED_VIEWS` every draw — reducing `null_view_hits` to **`0`** (`68,924` staged).
  - **3/4-Group `sendprep` (`host/sendprep.rs`), `queues.rs` Refinement & `kernel.rs` Log Hygiene:** Cleans redundant hot-path warnings and scales `sendprep` groups (`sendprep_3plus_splits`).
- **Wave 3 — Tiered Prewarm, Quad-Mask Foliage, TLAS `FAST_TRACE` & Audit Carbon #3 Fixes (`50bd393`, `7245321`):**
  - **Two-Tier Prewarm (`pipeline/make.rs`, `pipeline/blobs.rs`, `pipeline/pack.rs`, `pipeline/manifest.rs`):** Tier 0 prioritizes `drawn-first` + compute + quad pipelines under menu hold (~56 s hold completion), while Tier 1 prewarms undrawn pipelines at EcoQoS priority in background — **serialized strictly under `QUEUE.lock()` via `claim_tier1_unqueued`** to prevent any concurrent double-compile race (`BLOCKER-1` Audit Carbon fix). Paired with `128 MiB` bounded sequential `Pack::read_many_sorted` prefetch (`99.53%` hit rate) and bounded `1,500 ms` `manifest::save()`.
  - **`.pixel.quad` Replacement Variants (`apps/larp/build.rs`, `shader_replace.rs`, foliage HLSL):** Generates `1M` + `heap-2097152` `.pixel.quad.dxil` / `.slot` pairs compiled with `-DLARP_QUAD_MASK=1` (verified SM 6.0 `QuadReadLaneAt` helper-lane safe, `USER_QUAD_MASK` dword `17` ABI checked at load, `missing_wide_variants()` checks `.quad` wide pairs).
  - **Conditional TLAS `PREFER_FAST_TRACE` & Capabilities (`rt.rs`, `capabilities.rs`):** Enables `LARP_RT_TLAS_FAST_TRACE=1` (`rt_tlas_fast_trace = true`), reports `rt_blas_compacted` + `rt_blas_saved_mb`, and logs `SER` / `GPUUploadHeap` capabilities.
  - **Typed Null Buffer SRV Format-Support Guard (`descriptor/host.rs`):** Validates `D3D12_FEATURE_FORMAT_SUPPORT` (`D3D12_FORMAT_SUPPORT1_BUFFER`, cached `[AtomicU8; 256]`) before calling `CreateShaderResourceView` on `count == 0` typed buffer views.
- **Verified Live Playtest Benchmark (93.82 min continuous play on RTX 4060 Laptop 8 GB / i7-12650H, `--stream-budget 2950`, `0` crashes, `0` `vram_spill`):**
  - **Stability & Coverage:** `143,063` frames, **`0` crash**, **`0` `vram_spill`**, **`0` `null_view_hits`** (`68,924` empty views staged), **`90` shader replacements applied / `0` refused**.
  - **FPS & Frame-Time Consistency:** Session `avg_fps = 23.49 FPS` (`+2.9%` vs `v0.7` Wave 2's `22.84 FPS` over 54 min), `p01_low = 6.32 FPS`, `> 200 ms` heavy hitches only **`67` frames (`0.047%`)**, pipeline menu hold completed in `~56.3 s` with **`0.1` total dropped pipelines**.
  - **VRAM Pressure Relief (`--stream-budget 2950`):** Gameplay Tier 3 VRAM pressure dropped from **`53.1% → 10.4%`** (`0.0%` for the entire first 60 minutes), `peak_vram_mb = 6,443 MB` (ended in `Tier 2`), and `107,709` BLAS compactions saved **`7,059.8 MB`**.
  - **Unit & Hardware Tests:** `474 passed / 0 failed` (`larp-gpu` offline lib), `depth_twin` `1/1`, RTX 4060 hardware suite `6/6`, `--release` `0` warnings, dual dry-run bind (`LARP_RR=0/1`) `usable=88 / refused=0 / 0 missing`.
- **Telemetry:** `Larp-Antigravity-0.7.0` (adds `"v07_wave1"`, `"v07_wave2"`, `"v07_wave3"`, `"draw_buckets"`, `"stall_breakdown"`, `"active_config"`, and expanded `"capabilities"` JSON blocks).
- **Checkout / Rollback:**
  ```bash
  git checkout v0.7
  ```

### `v0.8` (Branch: `antigravity-v0.8`, Tag: `v0.8`)
- **Base Commit:** Built atop `v0.7` (`5127c17`) with 18+ commits focused on **permanent visual/stability fixes, CPU/VRAM efficiency on 8 GB GPUs, and zero-rebuild runtime tuning**.
- **Permanent Visual & Stability Fixes:**
  - **Character & Accessory Black-Artifact Fix:** Eliminated flying black texture corruption on character bodies, hats, and glasses (`LARP_TEXTURE_DETAIL=0`, restored `lod_scale`/`small_cull_threshold=default`, 100 MiB UI streaming category floor, `vrs_enabled=off` no-op in `list.rs`).
  - **TV / Bink Playback Fix:** Added `stage::changed(...)` invalidation in `Shadow::let_go_idle()` (`crates/larp-gpu/src/shadow.rs`) so recycled loose shadows never serve stale black frames to Bink video surfaces.
  - **Permanent UAF (`0xC0000005`) & Compute-List (`0x80004005`) Hardening:** Safe `LARP_ASYNC_COMPUTE=0` default with `LARP_SUBRENDER_WORKERS=6` (`0` cross-queue `compute_waits`), `LARP_SETTLE_AT_PRESENT=1` default for clean frame pacing and maximum GPU utilization.
  - **DLSS Preset M (Transformer Gen-2):** Default DLSS preset upgraded to `PRESET_M` (`dlss.rs`) with restored visual quality settings.
- **CPU, Descriptor & Streaming Efficiency:**
  - **Cross-Frame `CopyMemo` Retention (`descriptor/host.rs`, `draw.rs`):** Removed blind per-frame `CopyMemo::clear()`, widened `COPY_MEMO_SETS` (`256 → 512`), `COPY_MEMO_MAX_DELTA` (`128 → 512`), and `MEMO_SLOTS` (`64 → 256`) with dynamic bitshift and overflow/dead-weak telemetry.
  - **Progressive Pager Backoff (`pager.rs`):** 2-stage refusal backoff (`1..15` none, `16/32/48` `yield_now()`, `>=64 && %64==0` `250 µs` sleep at budget) eliminating CPU refusal spin-loops.
  - **Anti-Thrash Sparse Eviction (`sparse.rs`):** Tuned S3-FIFO thresholds (`IDLE_PRESSURE_US=2.0s`, `IDLE_EMERGENCY_US=1.75s`, Tier 3 `2.5s/4.5s/8.0s`, batch cap `32/48`) reducing `sparse_adaptive_unmaps` to **`0`**.
  - **Zero-Rebuild Runtime Tuning (`pipeline/manifest.rs`):** Registered `LARP_D3D12_DEBUG`, `LARP_TRACE_SCREEN`, `LARP_KEPT_MIPS_MB`, `LARP_VRAM_GOVERNOR`, `LARP_UPSCALER_SCALE`, and `LARP_FRAME_GENERATION` in `RUNTIME_ONLY` (`52` entries) so toggling them never invalidates `pipelines.lib`.
  - **Input & Quality of Life:** Vehicle weapon-wheel `Q → RB` fix, `0.5x` sniper scope sensitivity, zero-spin FG pacer, opt-in `LARP_TRACE_SCREEN=1` texture diagnostics (`v086_tex_diag`).
- **Verified Live Playtest Benchmark (RTX 4060 Laptop 8 GB / i7-12650H, `DLSS Balanced Preset M + FG 2x`, `LARP_SETTLE_AT_PRESENT=1`, `--card-budget 7000 --stream-budget 3750`):**
  - **Zero Spill & Zero Thrash:** `45,902` frames, **`0` crash**, **`0` `vram_spill`**, **`0` `sparse_adaptive_unmaps`** (`30,730` thrash saved), **`0%` Tier 3** (`peak_vram = 6,763 / 7,180 MB`, `peak_shared = 836 MB`).
  - **Streaming & FPS Gains (`3550 → 3750` A/B):** `stream_refusals/frame` dropped **`99.90%`** (`46.70/f → 0.045/f`), `avg_fps` `19.92 → 23.11 FPS` (`+16%`), `p1_low` `11.16 → 13.43 FPS`, `p01_low` `6.71 → 9.50 FPS` (`+41.6%`), dense urban FPS `16.49 → 19.80 FPS` (`+20.1%`), `gpu_bound_pct` in dense scenes `13.7% → 66.4%`, `stutters > 50 ms` cut by `53%`.
- **Checkout / Rollback:**
  ```bash
  git checkout v0.8
  ```

## Zero-Overhead Telemetry Module
Located in `crates/larp-gpu/src/telemetry.rs`, this module provides structured runtime diagnostics without impacting frame rendering:

- **Non-blocking I/O:** Uses a bounded `sync_channel` with `try_send` to offload JSON formatting and disk writes to a dedicated `larp-telemetry` background thread.
- **Outputs:**
  - `telemetry.jsonl`: 5-second periodic samples + automatic stutter snapshots (> 50 ms) with `stall_cause` classification.
  - `session_summary.json`: End-of-session aggregate metrics (average FPS, 1% & 0.1% lows, peak VRAM & shared GPU memory, stutter counts, peak draws).
- **Environment Controls:**
  - `LARP_TELEMETRY=0` disables telemetry collection.
  - `LARP_TELEMETRY_DIR=<path>` overrides the output directory.

## Build & Verification

```bash
# 1. Switch to the desired version
git checkout v0.8 # or: git checkout v0.7 / v0.6 / v0.5 / v0.4 / v0.3 / v0.2 / v0.1

# 2. Run telemetry & shader unit tests
cargo test -p larp-gpu --lib telemetry
cargo test -p larp-shader

# 3. Build the release binary
cargo build --release -p larp
```

## Security & Repository Hygiene
The repository `.gitignore` is hardened to prevent accidental commits of sensitive or disallowed files:
- Blocks `.env` files, private keys, API tokens, and credential files.
- Excludes runtime logs, telemetry dumps, shader/pipeline caches, and save directories.
- Excludes vendored crates (`/vendor`), build artifacts (`/target`), and compiled/proprietary binaries.
