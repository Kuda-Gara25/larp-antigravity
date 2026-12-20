# Larp - Antigravity

[![Latest Release](https://img.shields.io/github/v/release/Kuda-Gara25/larp-antigravity?label=latest%20release)](https://github.com/Kuda-Gara25/larp-antigravity/releases/latest)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

An open-source, performance- and 8 GB VRAM-focused fork of `larpcity/larp` (originally derived from `VIctory`), built in Rust for Windows x64 (`D3D12`).

> **Legal Notice:** **This repository contains source code only — no game files, copyrighted assets, encryption keys, or leaked executables.** You must supply your own legally obtained game files. Not affiliated with or endorsed by any game developer or publisher.

---

## Focus & Engineering Goals

`Larp - Antigravity` targets **higher FPS with lower CPU, GPU, and RAM waste on 8 GB VRAM GPUs** (NVIDIA RTX 30/40/50 & AMD RX 6000/7000/9000) without sacrificing visual fidelity:

- **Zero VRAM Spill on 8 GB Cards:** Adaptive distance-based mip governor, anti-thrash S3-FIFO sparse eviction, and progressive streaming-pager backoff.
- **Permanent Visual & Stability Fixes:** Character/accessory black-artifact elimination, Bink/TV shadow-invalidation fix, DLSS Preset M (Transformer Gen-2), and hardened UAF/compute-list safety.
- **Zero-Overhead Telemetry:** Dedicated background telemetry writer (`telemetry.jsonl` + `session_summary.json`) tracking per-frame `stream_refusals`, `vram_spill`, `cpu_prep_ms`, `gpu_busy_pct`, `copy_memo` miss/overflow rates, `bvh_ops`, `sparse_adaptive_unmaps`, and DirectStorage I/O.
- **Clean Distribution:** Reproducible Windows packaging (`package-release.ps1`), SHA-256 verification, `update.txt` manifest, and 1-click AmericasLauncher integration that preserves user saves and shader caches.

---

## Key Code Contributions (`v0.1` → `v0.8`)

Every version from `v0.1` through `v0.8` is archived by branch (`antigravity-v0.1` … `antigravity-v0.8`) and tag for inspection and rollback. Full technical changelog: **[docs/ANTIGRAVITY.md](docs/ANTIGRAVITY.md)**.

| Subsystem | Source Files | What Changed in `larp-antigravity` |
| :--- | :--- | :--- |
| **Streaming Pager Backoff** | [`crates/larp-gpu/src/pager.rs`](crates/larp-gpu/src/pager.rs) | 2-stage progressive refusal backoff (`1..15` none, `16/32/48` `yield_now()`, `>=64` `250 µs` sleep at budget), 100 MiB UI category floor, cumulative refusal telemetry + unit tests. |
| **Anti-Thrash Sparse Eviction** | [`crates/larp-gpu/src/sparse.rs`](crates/larp-gpu/src/sparse.rs) | 4-queue S3-FIFO eviction with tuned hysteresis (`IDLE_PRESSURE_US=2.0s`, `IDLE_EMERGENCY_US=1.75s`, Tier 3 `2.5s/4.5s/8.0s`, batch cap `32/48`) reducing `sparse_adaptive_unmaps` to `0`. |
| **Cross-Frame `CopyMemo` & Draws** | [`crates/larp-gpu/src/descriptor/host.rs`](crates/larp-gpu/src/descriptor/host.rs), [`crates/larp-gpu/src/draw.rs`](crates/larp-gpu/src/draw.rs) | Removed blind per-frame `CopyMemo::clear()`, widened `COPY_MEMO_SETS` (`256 → 512`), `COPY_MEMO_MAX_DELTA` (`128 → 512`), `MEMO_SLOTS` (`64 → 256`), dynamic bitshift, overflow/dead-weak counters. |
| **Bink / TV Shadow Invalidation** | [`crates/larp-gpu/src/shadow.rs`](crates/larp-gpu/src/shadow.rs) | Added `stage::changed(...)` invalidation inside `Shadow::let_go_idle()` under `LOOSE` lock so recycled shadow buffers never serve stale black frames to TV surfaces. |
| **8 GB VRAM Mip Governor** | [`crates/larp-gpu/src/cardmem.rs`](crates/larp-gpu/src/cardmem.rs), [`apps/larp/src/hooks.rs`](apps/larp/src/hooks.rs) | Distance-banded 4-tier VRAM governor with 128 MiB hysteresis keeping close-range textures sharp while preventing Shared RAM spill. |
| **Memory-Mapped Pipeline Pack** | [`crates/larp-gpu/src/pipeline/pack.rs`](crates/larp-gpu/src/pipeline/pack.rs), [`crates/larp-gpu/src/pipeline/manifest.rs`](crates/larp-gpu/src/pipeline/manifest.rs) | Win32 `CreateFileMappingW` O(1) `pipelines.lib` pack with BLAKE3-16 validation + `52` `RUNTIME_ONLY` env switches so runtime tuning never invalidates shader/pipeline caches. |
| **Visuals, DLSS & Diagnostics** | [`crates/larp-gpu/src/dlss.rs`](crates/larp-gpu/src/dlss.rs), [`crates/larp-gpu/src/texevents.rs`](crates/larp-gpu/src/texevents.rs), [`crates/larp-gpu/src/telemetry.rs`](crates/larp-gpu/src/telemetry.rs) | Default DLSS `PRESET_M` (Transformer Gen-2), opt-in `LARP_TRACE_SCREEN=1` diagnostics (`v086_tex_diag`), NVML GPU sensors, and zero-overhead JSONL/summary telemetry. |
| **Installer & Release Tooling** | [`tools/americaslauncher/`](tools/americaslauncher/) | 1-click AmericasLauncher installer/updater (`Add-to-AmericasLauncher.cmd`, `install-americaslauncher.ps1`), privacy-audited release packager (`package-release.ps1`), and GitHub Actions release workflow. |

---

## Verified Benchmark (`v0.8`, Self-Reported)

Measured on **NVIDIA RTX 4060 Laptop (8 GB VRAM) + Intel Core i7-12650H**, Windows 11 x64, `1920×1080`, `DLSS Balanced (Preset M) + FG 2x`, `LARP_SETTLE_AT_PRESENT=1`, `LARP_TEXTURE_DETAIL=0`, `LARP_SUBRENDER_WORKERS=6`, `LARP_ASYNC_COMPUTE=0`:

| Metric (per frame) | `--stream-budget 3550` (`53,956` f) | **`--stream-budget 3750` (`45,902` f)** | Delta |
| :--- | :---: | :---: | :--- |
| **Avg / `p1_low` / `p01_low` FPS** | `19.92 / 11.16 / 6.71` | **`23.11 / 13.43 / 9.50`** | **`+16.0%` avg · `+41.6%` p01** |
| **Dense Urban FPS (`7k–10k` draws)** | `16.49 FPS` | **`19.80 FPS`** | **`+20.1%`** |
| **`stream_refusals / frame`** | `46.70 / f` | **`0.045 / f`** | **`-99.90%` (`1,044×` lower)** |
| **`vram_spill` / `Tier 3` %** | `0` / `0%` | **`0` / `0%`** | `peak_vram 6,763 / 7,180 MB` |
| **`peak_shared_mb`** | `1,049 MB` | **`836 MB`** | **`-213 MB`** |
| **`sparse_adaptive_unmaps`** | `0` | **`0`** (`30,730` thrash saved) | Zero thrashing |
| **`gpu_bound_pct` (dense)** | `13.7%` | **`66.4%`** | GPU-bound restored |
| **Stutters `> 50 ms`** | `43.4%` | **`20.4%`** | **`-53%`** |

*(Results are self-reported from local telemetry logs; third-party reproduction reports are welcome in Issues.)*

---

## Quick Start

### Option A: 1-Click Install for AmericasLauncher Users
1. Download **`Add-to-AmericasLauncher.cmd`** from **[Releases (`v0.8`)](https://github.com/Kuda-Gara25/larp-antigravity/releases/latest)** and run it.
2. It downloads **`larp-antigravity-v0.8-win64-FULL.zip`**, verifies its **SHA-256** against `SHA256SUMS-v0.8.txt`, copies binaries into `%LOCALAPPDATA%\AmericasLauncher\sources\larp-antigravity` (**preserving `data\` saves and `cache\`**), auto-detects NVIDIA/AMD, and registers **`Larp - Antigravity (v0.8)`**.
3. Open **AmericasLauncher**, choose **`Larp - Antigravity (v0.8)`**, and click **Launch**.

### Option B: Standalone Package
1. Download **`larp-antigravity-v0.8-win64-FULL.zip`** from **[Releases](https://github.com/Kuda-Gara25/larp-antigravity/releases/latest)** (or **`larp-antigravity-v0.8-win64-update.zip`** to update an existing folder).
2. Extract, run `configure.cmd` once to point to your local game folder, and launch via `series-s.cmd` (8–12 GB VRAM) or `series-x.cmd` (16 GB+ VRAM).
3. **NVIDIA GPUs (recommended once in Admin PowerShell):**
   ```powershell
   .\bin\larp.exe nv-profile --mb 2048
   ```
   *(Use `--mb 1024` on 8–10 GB cards if preferred.)*

---

## Known Issues

Tracked transparently in **[GitHub Issues](https://github.com/Kuda-Gara25/larp-antigravity/issues)**:

- **[#1](https://github.com/Kuda-Gara25/larp-antigravity/issues/1):** In-game Smartphone display turns black after ~0.7s when stationary *(workaround: sprint or quickly pan camera while opening phone)*.
- **[#2](https://github.com/Kuda-Gara25/larp-antigravity/issues/2):** `LARP_ASYNC_COMPUTE=1` triggers `0x80004005` (`E_FAIL`) — kept `0` by default pending D3D12 Debug Layer capture.
- **[#3](https://github.com/Kuda-Gara25/larp-antigravity/issues/3):** Dense urban `copy_memo` miss rate (`~43.5%`, `2,511` overflows) and `bvh_ops` (`~22/f`) — targeted for `v0.9`.
- **[#4](https://github.com/Kuda-Gara25/larp-antigravity/issues/4):** Initial 5–12s startup pause during warm-manifest / DirectStorage load with `LARP_PIPELINE_HOLD_PRIORITY=normal`.

For bug reports, generate a sanitized log bundle (Windows username stripped automatically):
```powershell
.\bin\larp.exe zip-logs
```

---

## Building & Packaging from Source

```powershell
# 1. Run unit tests
cargo test -p larp-gpu --lib pager
cargo test -p larp-gpu --lib sparse
cargo test -p larp-gpu --lib manifest

# 2. Build release binary
cargo build --release -p larp

# 3. Package clean release archives with SHA-256 & privacy scan
.\tools\americaslauncher\package-release.ps1 -Version v0.8
```

## Documentation
- **[docs/ANTIGRAVITY.md](docs/ANTIGRAVITY.md)** — Full `v0.1`–`v0.8` technical changelog & telemetry reference
- **[docs/setup-and-quickstart.md](docs/setup-and-quickstart.md)** — Detailed setup, `nv-profile`, save migration
- **[docs/troubleshooting-and-crashes.md](docs/troubleshooting-and-crashes.md)** — Exit codes & crash diagnostics
- **[docs/environment-variables.md](docs/environment-variables.md)** — Full `LARP_*` reference
- **[docs/controls-and-input.md](docs/controls-and-input.md)** — KBM, DualSense & `controls.example.ini`

## License
Licensed under **GPL-3.0-or-later** — see **[LICENSE](LICENSE)**.
