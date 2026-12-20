#requires -Version 5.1
<#
.SYNOPSIS
    1-Click Helper untuk memasukkan Larp - Antigravity v0.8 ke AmericasLauncher Anda (NVIDIA & AMD).
.DESCRIPTION
    Menginstal paket runtime prebuilt `larp-antigravity` ke `%LOCALAPPDATA%\AmericasLauncher\sources\larp-antigravity`
    tanpa menghapus save game (`data\`) maupun shader cache (`cache\`), mendeteksi GPU (NVIDIA / AMD),
    serta mendaftarkan runner `Larp - Antigravity (v0.8)` di `Data\runners.json` dan `config.json`.
#>
param(
    [string]$SourceDir,
    [string]$AmericasLauncherDir,
    [string]$AppDataLauncherDir = (Join-Path $env:LOCALAPPDATA 'AmericasLauncher'),
    [switch]$NonInteractive
)

$ErrorActionPreference = 'Stop'

function Resolve-SourceDir {
    param([string]$Candidate)
    if ($Candidate -and (Test-Path (Join-Path $Candidate 'bin\larp.exe'))) {
        return (Resolve-Path $Candidate).Path
    }
    $scriptParent = Split-Path -Parent $PSScriptRoot
    foreach ($dir in @($PSScriptRoot, $scriptParent)) {
        if ($dir -and (Test-Path (Join-Path $dir 'bin\larp.exe'))) {
            return (Resolve-Path $dir).Path
        }
    }
    throw 'Folder paket Larp (berisi bin\larp.exe) tidak ditemukan.'
}

function Test-IsAmericasLauncherDir {
    param([string]$Dir)
    if ([string]::IsNullOrWhiteSpace($Dir) -or -not (Test-Path $Dir)) {
        return $false
    }
    $hasExe = Test-Path (Join-Path $Dir 'AmericasLauncher.exe')
    $hasRunners = Test-Path (Join-Path $Dir 'Data\runners.json')
    return ($hasExe -or $hasRunners)
}

function Find-AmericasLauncherDir {
    param(
        [string]$ExplicitDir,
        [string]$AppDataDir,
        [switch]$NoDialog
    )

    if ($ExplicitDir) {
        if (Test-IsAmericasLauncherDir $ExplicitDir) {
            return (Resolve-Path $ExplicitDir).Path
        }
        throw "Folder AmericasLauncher tidak valid: $ExplicitDir (tidak ada AmericasLauncher.exe atau Data\runners.json)"
    }

    $candidates = New-Object System.Collections.Generic.List[string]

    # 1. Dari config.json GameFolder parent (contoh: D:\...\Grand Theft Auto VI\_game -> parent)
    $cfgPath = Join-Path $AppDataDir 'config.json'
    if (Test-Path $cfgPath) {
        try {
            $cfg = Get-Content -LiteralPath $cfgPath -Raw -Encoding UTF8 | ConvertFrom-Json
            if ($cfg.GameFolder) {
                $candidates.Add((Split-Path -Parent $cfg.GameFolder))
                $candidates.Add($cfg.GameFolder)
            }
        } catch { }
    }

    # 2. Dari proses AmericasLauncher yang sedang berjalan
    try {
        $procs = Get-Process -Name 'AmericasLauncher' -ErrorAction SilentlyContinue
        foreach ($p in $procs) {
            if ($p.Path) {
                $candidates.Add((Split-Path -Parent $p.Path))
            }
        }
    } catch { }

    # 3. Dari folder kerja / induk skrip saat ini
    $cur = $PSScriptRoot
    for ($i = 0; $i -lt 5 -and $cur; $i++) {
        $candidates.Add($cur)
        $cur = Split-Path -Parent $cur
    }

    # 4. Dari shortcut Desktop & Start Menu (*.lnk)
    try {
        $wsh = New-Object -ComObject WScript.Shell
        $shortcutRoots = @(
            [Environment]::GetFolderPath('Desktop'),
            [Environment]::GetFolderPath('CommonDesktopDirectory'),
            [Environment]::GetFolderPath('StartMenu'),
            [Environment]::GetFolderPath('CommonStartMenu')
        ) | Where-Object { $_ -and (Test-Path $_) }
        foreach ($root in $shortcutRoots) {
            Get-ChildItem -Path $root -Filter '*.lnk' -Recurse -ErrorAction SilentlyContinue | ForEach-Object {
                try {
                    $target = $wsh.CreateShortcut($_.FullName).TargetPath
                    if ($target -and $target -like '*AmericasLauncher*.exe') {
                        $candidates.Add((Split-Path -Parent $target))
                    }
                } catch { }
            }
        }
    } catch { }

    # 5. Lokasi umum di drive C/D/E (maks kedalaman 2)
    foreach ($root in @('C:\Games', 'D:\', 'E:\', 'C:\Program Files', 'C:\Program Files (x86)')) {
        if (-not (Test-Path $root)) { continue }
        Get-ChildItem -Path $root -Directory -ErrorAction SilentlyContinue | ForEach-Object {
            $candidates.Add($_.FullName)
            Get-ChildItem -Path $_.FullName -Directory -ErrorAction SilentlyContinue | ForEach-Object {
                $candidates.Add($_.FullName)
            }
        }
    }

    foreach ($c in ($candidates | Select-Object -Unique)) {
        if (Test-IsAmericasLauncherDir $c) {
            return (Resolve-Path $c).Path
        }
    }

    if ($NoDialog) {
        throw 'Folder instalasi AmericasLauncher tidak ditemukan secara otomatis.'
    }

    # Fallback UI Picker (tidak perlu mengetik path)
    Add-Type -AssemblyName System.Windows.Forms
    $dialog = New-Object System.Windows.Forms.FolderBrowserDialog
    $dialog.Description = 'Pilih folder instalasi AmericasLauncher (yang berisi AmericasLauncher.exe dan folder Data)'
    $dialog.ShowNewFolderButton = $false
    if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
        $picked = $dialog.SelectedPath
        if (Test-IsAmericasLauncherDir $picked) {
            return (Resolve-Path $picked).Path
        }
        throw "Folder yang dipilih ($picked) tidak memiliki AmericasLauncher.exe atau Data\runners.json."
    }

    throw 'Penambahan runner dibatalkan oleh pengguna.'
}

function Detect-GpuVendor {
    $adapters = Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue
    $names = @()
    foreach ($a in $adapters) {
        if ($a.Name) { $names += $a.Name }
    }
    foreach ($n in $names) {
        if ($n -match 'NVIDIA|GeForce|RTX|GTX') { return 'nvidia' }
    }
    foreach ($n in $names) {
        if ($n -match 'AMD|Radeon') { return 'amd' }
    }
    return 'nvidia'
}

function Stop-AmericasLauncherIfRunning {
    param([switch]$AutoClose)
    $procs = Get-Process -Name 'AmericasLauncher' -ErrorAction SilentlyContinue
    if (-not $procs) { return }
    if (-not $AutoClose) {
        $ans = Read-Host 'AmericasLauncher sedang berjalan. Tutup otomatis agar pengaturan aman disimpan? [Y/n]'
        if ($ans -and $ans.Trim() -notin @('Y', 'y', 'Yes', 'yes', '')) {
            throw 'Harap tutup AmericasLauncher terlebih dahulu lalu jalankan installer ini lagi.'
        }
    }
    $procs | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Seconds 2
}

function Write-Utf8NoBomJson {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)]$Object,
        [switch]$AsArray
    )
    $parent = Split-Path -Parent $Path
    if ($parent -and -not (Test-Path $parent)) {
        New-Item -ItemType Directory -Force -Path $parent | Out-Null
    }
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    if ($AsArray) {
        $arr = New-Object System.Collections.Generic.List[object]
        foreach ($item in $Object) {
            $arr.Add($item)
        }
        $json = ConvertTo-Json -InputObject @($arr.ToArray()) -Depth 15
    } else {
        $json = ConvertTo-Json -InputObject $Object -Depth 15
    }
    [System.IO.File]::WriteAllText($Path, $json, $utf8NoBom)
}

function Expand-RunnerList {
    param($ParsedJson)
    $flat = New-Object System.Collections.Generic.List[object]
    $flatten = {
        param($Node)
        if ($null -eq $Node) { return }
        if ($Node -is [System.Array] -or ($Node -is [System.Collections.IEnumerable] -and -not ($Node -is [string]) -and -not ($Node -is [System.Collections.IDictionary]))) {
            foreach ($child in $Node) {
                & $flatten $child
            }
            return
        }
        if ($Node.PSObject.Properties['id'] -and -not [string]::IsNullOrWhiteSpace([string]$Node.id)) {
            $flat.Add($Node)
        }
    }
    & $flatten $ParsedJson
    return ,$flat.ToArray()
}

function Copy-LarpRuntimeSafe {
    param(
        [Parameter(Mandatory = $true)][string]$Src,
        [Parameter(Mandatory = $true)][string]$Dst
    )
    foreach ($sub in @('', 'bin', 'data', 'cache', 'logs')) {
        $dir = if ($sub) { Join-Path $Dst $sub } else { $Dst }
        if (-not (Test-Path $dir)) {
            New-Item -ItemType Directory -Force -Path $dir | Out-Null
        }
    }

    # Sinkronkan folder bin\ (mempertahankan subdirektori D3D12, dlss, fsr, shader-replace)
    $srcBin = Join-Path $Src 'bin'
    $dstBin = Join-Path $Dst 'bin'
    & robocopy $srcBin $dstBin /E /PURGE /NFL /NDL /NJH /NJS /NC /NS /NP | Out-Null
    if ($LASTEXITCODE -gt 7) {
        throw "Gagal menyalin folder bin\ (robocopy exit code $LASTEXITCODE)"
    }

    # Salin ulang skrip root yang selalu aman diperbarui
    foreach ($f in @('configure.cmd', 'series-s.cmd', 'series-x.cmd', 'LICENSE', 'ANTIGRAVITY.md')) {
        $s = Join-Path $Src $f
        if (Test-Path $s) {
            Copy-Item -LiteralPath $s -Destination (Join-Path $Dst $f) -Force
        }
    }

    # Jaga opsi/kontrol/save user agar tidak tertimpa bila sudah ada
    foreach ($f in @('options.ini', 'controls.ini')) {
        $s = Join-Path $Src $f
        $d = Join-Path $Dst $f
        if ((Test-Path $s) -and -not (Test-Path $d)) {
            Copy-Item -LiteralPath $s -Destination $d
        }
    }
}

function New-EnvItem {
    param([string]$Name, [string]$Value, [string]$Desc)
    return [ordered]@{ name = $Name; value = $Value; desc = $Desc }
}

function New-AntigravityRunnerEntry {
    param([string]$InstallRoot)

    $cacheDir = Join-Path $InstallRoot 'cache'
    $dataDir  = Join-Path $InstallRoot 'data'
    $logsDir  = Join-Path $InstallRoot 'logs'
    $dlssDir  = Join-Path $InstallRoot 'bin\dlss'
    $fsrDir   = Join-Path $InstallRoot 'bin\fsr'

    $nvidiaEnv = @(
        (New-EnvItem 'LARP_FAST_SHADER_MATH' '1' 'Gelombang 3: opt-in scoped float fast-math dengan denylist PR #3251/#1416.'),
        (New-EnvItem 'LARP_PIPELINE_HOLD_PRIORITY' 'normal' 'Menjalankan compile menu pada P-Core NORMAL priority.'),
        (New-EnvItem 'LARP_COPY_MEMO' '1' '4-way range CopyMemo untuk State::bind overhead rendah.'),
        (New-EnvItem 'LARP_DESC_DIRTY_CACHE' '1' '2-way thread-local LayoutCache untuk tablefill.'),
        (New-EnvItem 'LARP_ADAPTIVE_EVICT' '1' '4-queue S3-FIFO sparse eviction dengan exponential backoff anti-thrashing.'),
        (New-EnvItem 'LARP_GPU_UPLOAD_RINGS' '1' 'GPU_UPLOAD/ReBAR ring allocation dengan batas aman 64 MiB.'),
        (New-EnvItem 'LARP_GPU_UPLOAD_BUDGET_MB' '64' 'Batas keras 64 MiB untuk staging ring di GPU 8 GB.'),
        (New-EnvItem 'LARP_BARRIER_BATCH' '1' 'Deduplikasi dan coalescing enhanced barrier zero-alloc.'),
        (New-EnvItem 'LARP_PIPELINE_PACK' '1' 'Single memory-mapped pipelines.lib pack untuk loading instan.'),
        (New-EnvItem 'LARP_VRAM_GOVERNOR' '1' 'VRAM Mip Governor per-jarak agar area dekat tetap tajam tanpa spill.'),
        (New-EnvItem 'LARP_SUBRENDER_WORKERS' '6' 'Jumlah subrender worker optimal (bebas cross-queue compute_waits).'),
        (New-EnvItem 'LARP_ASYNC_COMPUTE' '0' 'Default aman (0) untuk mencegah error D3D12 0x80004005.'),
        (New-EnvItem 'LARP_OCCLUSION_VISIBLE' '1' 'Mengurangi flicker/occlusion stall pada objek & UI dinamis.'),
        (New-EnvItem 'LARP_RT_BUILD_MODE' 'default' 'Mode build BVH default dengan split static/dynamic.'),
        (New-EnvItem 'LARP_RT_STATIC_FAST_TRACE' '1' 'Static BLAS -> PREFER_FAST_TRACE; dynamic TLAS/BLAS -> PREFER_FAST_BUILD.'),
        (New-EnvItem 'LARP_CLEAN_RENDER_GRID' '1' 'Snap resolusi 16:9 ke kelipatan 16 yang bersih (#1816 fix).'),
        (New-EnvItem 'LARP_RR' '0' 'DLSS Ray Reconstruction (set 1 di F10 jika ingin aktif).'),
        (New-EnvItem 'LARP_SETTLE_AT_PRESENT' '1' 'Menstabilkan sinkronisasi present & memaksimalkan utilisasi GPU tanpa menambah stream refusal.'),
        (New-EnvItem 'LARP_NVIDIA_SHADOW_REPLACE' 'auto' 'Menggunakan shader bayangan teroptimasi -O3 untuk NVIDIA.'),
        (New-EnvItem 'LARP_DESCRIPTOR_STRIPES' '1' 'Hashed descriptor lock striping (#1064) untuk kota padat.'),
        (New-EnvItem 'LARP_KEEP_WORLD_LOAD' '1' 'Menahan pipeline world-load populer agar bebas hitch.'),
        (New-EnvItem 'LARP_TEXTURE_AT_CACHE' '1' 'Per-thread texture_at lookup cache (#1279).'),
        (New-EnvItem 'LARP_SHARPENING' 'off' 'Sharpening off default agar tepi malam bebas halo.'),
        (New-EnvItem 'LARP_RESOLUTION' '1080p' 'Resolusi output 1920x1080.'),
        (New-EnvItem 'LARP_UPSCALER' 'dlss' 'Menggunakan NVIDIA DLSS (Preset M Transformer Gen-2).'),
        (New-EnvItem 'LARP_UPSCALER_SCALE' 'balanced' 'DLSS Balanced 1024x576 internal (optimal untuk 8 GB VRAM).'),
        (New-EnvItem 'LARP_FRAME_GENERATION' '2x' 'DLSS Frame Generation 2x.'),
        (New-EnvItem 'LARP_FRAME_GENERATOR' 'dlss' 'Generator frame NVIDIA DLSS.'),
        (New-EnvItem 'LARP_REFLEX' 'boost' 'NVIDIA Reflex + Boost untuk respons input & kestabilan clock.'),
        (New-EnvItem 'LARP_TEXTURE_DETAIL' '0' 'Tekstur resolusi penuh tanpa penurunan mip (aman dengan --stream-budget 3750 & VRAM Governor).'),
        (New-EnvItem 'LARP_FG_HUDLESS' '0' 'Hemat VRAM saat Frame Generation aktif.'),
        (New-EnvItem 'LARP_PIPELINE_WAIT_MS' '8' 'Batas tunggu kompilasi per frame maksimal 8 ms.'),
        (New-EnvItem 'LARP_FRAME_RATE' '60' 'Target frame rate dasar 60 FPS.'),
        (New-EnvItem 'LARP_CONTROLS' 'auto' 'Otomatis mendeteksi Mouse & Keyboard atau Gamepad.'),
        (New-EnvItem 'LARP_KEYBOARD_DRIVING' '1' 'Kontrol menyetir gaya PC (W/S/Shift/Ctrl).'),
        (New-EnvItem 'LARP_VEHICLE_AUTO_CENTER' 'auto' 'Kamera bebas selama jeda 4.5s sebelum auto-center (F8 untuk ubah).'),
        (New-EnvItem 'LARP_VEHICLE_AUTO_CENTER_DELAY' '4.5' 'Jeda kamera 4.5 detik di kendaraan dan jalan kaki.'),
        (New-EnvItem 'LARP_PROMPTS' 'auto' 'Menyesuaikan ikon tombol Keyboard atau Controller secara otomatis.'),
        (New-EnvItem 'LARP_DS_TRIGGERS' '1' 'Adaptive trigger DualSense bila controller PlayStation tersambung.'),
        (New-EnvItem 'LARP_CACHE_DIR' $cacheDir 'Folder cache shader & pipelines.lib terisolasi.'),
        (New-EnvItem 'LARP_DATA_DIR' $dataDir 'Folder save game & settings.ini terisolasi.'),
        (New-EnvItem 'LARP_TELEMETRY_DIR' $logsDir 'Folder output telemetry.jsonl & session_summary.json.'),
        (New-EnvItem 'LARP_DLSS_PATH' $dlssDir 'Folder DLL NVIDIA DLSS & Frame Generation bawaan.'),
        (New-EnvItem 'LARP_FSR_PATH' $fsrDir 'Folder DLL AMD FSR bawaan.')
    )

    $amdEnv = @(
        (New-EnvItem 'LARP_FAST_SHADER_MATH' '1' 'Gelombang 3: opt-in scoped float fast-math dengan denylist PR #3251/#1416.'),
        (New-EnvItem 'LARP_PIPELINE_HOLD_PRIORITY' 'normal' 'Menjalankan compile menu pada P-Core NORMAL priority.'),
        (New-EnvItem 'LARP_COPY_MEMO' '1' '4-way range CopyMemo untuk State::bind overhead rendah.'),
        (New-EnvItem 'LARP_DESC_DIRTY_CACHE' '1' '2-way thread-local LayoutCache untuk tablefill.'),
        (New-EnvItem 'LARP_ADAPTIVE_EVICT' '1' '4-queue S3-FIFO sparse eviction dengan exponential backoff anti-thrashing.'),
        (New-EnvItem 'LARP_GPU_UPLOAD_RINGS' '1' 'GPU_UPLOAD/ReBAR ring allocation dengan batas aman 64 MiB.'),
        (New-EnvItem 'LARP_GPU_UPLOAD_BUDGET_MB' '64' 'Batas keras 64 MiB untuk staging ring di GPU 8 GB.'),
        (New-EnvItem 'LARP_BARRIER_BATCH' '1' 'Deduplikasi dan coalescing enhanced barrier zero-alloc.'),
        (New-EnvItem 'LARP_PIPELINE_PACK' '1' 'Single memory-mapped pipelines.lib pack untuk loading instan.'),
        (New-EnvItem 'LARP_VRAM_GOVERNOR' '1' 'VRAM Mip Governor per-jarak agar area dekat tetap tajam tanpa spill.'),
        (New-EnvItem 'LARP_SUBRENDER_WORKERS' '6' 'Jumlah subrender worker optimal untuk kestabilan CPU.'),
        (New-EnvItem 'LARP_ASYNC_COMPUTE' '0' 'Default aman (0) untuk kestabilan driver AMD Radeon.'),
        (New-EnvItem 'LARP_OCCLUSION_VISIBLE' '1' 'Mengurangi flicker/occlusion stall pada objek & UI dinamis.'),
        (New-EnvItem 'LARP_RT_BUILD_MODE' 'default' 'Mode build BVH default dengan split static/dynamic.'),
        (New-EnvItem 'LARP_RT_STATIC_FAST_TRACE' '1' 'Static BLAS -> PREFER_FAST_TRACE; dynamic TLAS/BLAS -> PREFER_FAST_BUILD.'),
        (New-EnvItem 'LARP_CLEAN_RENDER_GRID' '1' 'Snap resolusi 16:9 ke kelipatan 16 yang bersih (#1816 fix).'),
        (New-EnvItem 'LARP_RR' '0' 'DLSS Ray Reconstruction khusus NVIDIA; tetap 0 di AMD.'),
        (New-EnvItem 'LARP_SETTLE_AT_PRESENT' '1' 'Menstabilkan sinkronisasi present & utilisasi GPU.'),
        (New-EnvItem 'LARP_DESCRIPTOR_STRIPES' '1' 'Hashed descriptor lock striping (#1064).'),
        (New-EnvItem 'LARP_KEEP_WORLD_LOAD' '1' 'Menahan pipeline world-load populer agar bebas hitch.'),
        (New-EnvItem 'LARP_TEXTURE_AT_CACHE' '1' 'Per-thread texture_at lookup cache (#1279).'),
        (New-EnvItem 'LARP_SHARPENING' 'off' 'Sharpening off default agar tepi malam bebas halo.'),
        (New-EnvItem 'LARP_RESOLUTION' '1080p' 'Resolusi output 1920x1080.'),
        (New-EnvItem 'LARP_UPSCALER' 'fsr' 'Menggunakan AMD FidelityFX Super Resolution (FSR).'),
        (New-EnvItem 'LARP_UPSCALER_SCALE' 'balanced' 'FSR Balanced 1024x576 internal (optimal untuk 8 GB VRAM).'),
        (New-EnvItem 'LARP_FRAME_GENERATION' '2x' 'AMD FSR Frame Generation 2x.'),
        (New-EnvItem 'LARP_FRAME_GENERATOR' 'fsr' 'Generator frame AMD FSR.'),
        (New-EnvItem 'LARP_TEXTURE_DETAIL' '0' 'Tekstur resolusi penuh tanpa penurunan mip.'),
        (New-EnvItem 'LARP_FG_HUDLESS' '0' 'Hemat VRAM saat Frame Generation aktif.'),
        (New-EnvItem 'LARP_PIPELINE_WAIT_MS' '8' 'Batas tunggu kompilasi per frame maksimal 8 ms.'),
        (New-EnvItem 'LARP_FRAME_RATE' '60' 'Target frame rate dasar 60 FPS.'),
        (New-EnvItem 'LARP_CONTROLS' 'auto' 'Otomatis mendeteksi Mouse & Keyboard atau Gamepad.'),
        (New-EnvItem 'LARP_KEYBOARD_DRIVING' '1' 'Kontrol menyetir gaya PC (W/S/Shift/Ctrl).'),
        (New-EnvItem 'LARP_VEHICLE_AUTO_CENTER' 'auto' 'Kamera bebas selama jeda 4.5s sebelum auto-center (F8 untuk ubah).'),
        (New-EnvItem 'LARP_VEHICLE_AUTO_CENTER_DELAY' '4.5' 'Jeda kamera 4.5 detik di kendaraan dan jalan kaki.'),
        (New-EnvItem 'LARP_PROMPTS' 'auto' 'Menyesuaikan ikon tombol Keyboard atau Controller secara otomatis.'),
        (New-EnvItem 'LARP_DS_TRIGGERS' '1' 'Adaptive trigger DualSense bila controller PlayStation tersambung.'),
        (New-EnvItem 'LARP_CACHE_DIR' $cacheDir 'Folder cache shader & pipelines.lib terisolasi.'),
        (New-EnvItem 'LARP_DATA_DIR' $dataDir 'Folder save game & settings.ini terisolasi.'),
        (New-EnvItem 'LARP_TELEMETRY_DIR' $logsDir 'Folder output telemetry.jsonl & session_summary.json.'),
        (New-EnvItem 'LARP_DLSS_PATH' $dlssDir 'Folder runtime opsional.'),
        (New-EnvItem 'LARP_FSR_PATH' $fsrDir 'Folder DLL AMD FSR bawaan.')
    )

    return [ordered]@{
        id = 'larp-antigravity'
        name = 'Larp - Antigravity (v0.8)'
        gitUrl = 'https://github.com/Kuda-Gara25/larp-antigravity.git'
        dependencies = @(
            [ordered]@{
                name = 'Git'
                wingetId = 'Git.Git'
                check = 'command:git'
            }
        )
        buildCommands = @()
        exe = 'bin\larp.exe'
        launchArgs = 'run "{gameExe}" --execute'
        notes = 'Prebuilt Larp - Antigravity v0.8 (Permanent character black-artifact & TV/Bink fixes, DLSS Preset M, cross-frame CopyMemo, progressive pager backoff, anti-thrash S3-FIFO sparse eviction, zero-spin FG pacer, 0 vram_spill & 0.045/f stream refusals).'
        recommended = [ordered]@{
            nvidia = [ordered]@{
                summary = 'Preset optimal NVIDIA (RTX 30/40/50 8 GB+): Series S + DLSS Balanced Preset M + 2x FG + Reflex Boost + LARP_SETTLE_AT_PRESENT=1 + --stream-budget 3750 (0 vram_spill, 0 sparse unmaps).'
                args = '--card-budget 7000 --stream-budget 3750'
                env = $nvidiaEnv
            }
            amd = [ordered]@{
                summary = 'Preset optimal AMD Radeon (RX 6000/7000/9000): Series S + FSR Balanced 1080p + 2x FG + LARP_SETTLE_AT_PRESENT=1 + --stream-budget 3550.'
                args = '--card-budget 6600 --stream-budget 3550'
                env = $amdEnv
            }
        }
    }
}

Write-Host '==========================================================' -ForegroundColor Cyan
Write-Host '  Tambahkan Larp - Antigravity v0.8 ke AmericasLauncher' -ForegroundColor Cyan
Write-Host '==========================================================' -ForegroundColor Cyan
Write-Host ''

$resolvedSrc = Resolve-SourceDir -Candidate $SourceDir
Write-Host "[1/5] Paket sumber       : $resolvedSrc"

$launcherDir = Find-AmericasLauncherDir -ExplicitDir $AmericasLauncherDir -AppDataDir $AppDataLauncherDir -NoDialog:$NonInteractive
Write-Host "[2/5] AmericasLauncher   : $launcherDir"

Stop-AmericasLauncherIfRunning -AutoClose:$NonInteractive

$gpuVendor = Detect-GpuVendor
Write-Host "[3/5] GPU terdeteksi     : $($gpuVendor.ToUpper())"

$installRoot = Join-Path $AppDataLauncherDir 'sources\larp-antigravity'
Write-Host "[4/5] Memasang runtime ke: $installRoot (save & cache aman)..."
Copy-LarpRuntimeSafe -Src $resolvedSrc -Dst $installRoot

# 1. Perbarui <AmericasLauncher>\Data\runners.json (aman terhadap perilaku array PowerShell 5.1)
$runnersPath = Join-Path $launcherDir 'Data\runners.json'
$runnersLastBak = "$runnersPath.bak-last"
if (-not (Test-Path (Join-Path $launcherDir 'Data'))) {
    New-Item -ItemType Directory -Force -Path (Join-Path $launcherDir 'Data') | Out-Null
}
$existingRunners = @()
if (Test-Path $runnersPath) {
    if (-not (Test-Path "$runnersPath.bak-v08")) {
        Copy-Item -LiteralPath $runnersPath -Destination "$runnersPath.bak-v08" -Force
    }
    Copy-Item -LiteralPath $runnersPath -Destination $runnersLastBak -Force
    $rawParsedRunners = Get-Content -LiteralPath $runnersPath -Raw -Encoding UTF8 | ConvertFrom-Json
    $existingRunners = Expand-RunnerList -ParsedJson $rawParsedRunners
}

$preservedIds = New-Object System.Collections.Generic.List[string]
$updatedRunners = New-Object System.Collections.Generic.List[object]
foreach ($runner in $existingRunners) {
    $rid = [string]$runner.id
    if ($rid -ne 'larp-antigravity' -and $rid -ne 'larp-antigravity-v06') {
        $updatedRunners.Add($runner)
        $preservedIds.Add($rid)
    }
}
$newEntry = New-AntigravityRunnerEntry -InstallRoot $installRoot
$updatedRunners.Add($newEntry)

Write-Utf8NoBomJson -Path $runnersPath -Object $updatedRunners.ToArray() -AsArray

# Verifikasi pasca-tulis: pastikan JSON array datar, bebas nested-array, dan semua runner lama utuh
try {
    $verifyParsed = Get-Content -LiteralPath $runnersPath -Raw -Encoding UTF8 | ConvertFrom-Json
    if (-not ($verifyParsed -is [System.Array])) {
        throw 'runners.json tidak berbentuk JSON array.'
    }
    $verifyIds = New-Object System.Collections.Generic.List[string]
    foreach ($v in $verifyParsed) {
        if ($v -is [System.Array] -or -not ($v.PSObject.Properties['id']) -or [string]::IsNullOrWhiteSpace([string]$v.id)) {
            throw 'Terdeteksi elemen korup atau nested-array pada runners.json.'
        }
        $verifyIds.Add([string]$v.id)
    }
    foreach ($pidCheck in $preservedIds) {
        if (-not $verifyIds.Contains($pidCheck)) {
            throw "Runner lama '$pidCheck' hilang setelah penulisan runners.json."
        }
    }
    if (-not $verifyIds.Contains('larp-antigravity')) {
        throw "Runner 'larp-antigravity' tidak ditemukan setelah penulisan runners.json."
    }
    if (Test-Path $runnersLastBak) {
        Remove-Item -LiteralPath $runnersLastBak -Force -ErrorAction SilentlyContinue
    }
} catch {
    if (Test-Path $runnersLastBak) {
        Copy-Item -LiteralPath $runnersLastBak -Destination $runnersPath -Force
    }
    throw "Verifikasi runners.json gagal (dikembalikan otomatis dari backup): $($_.Exception.Message)"
}

# 2. Perbarui %LOCALAPPDATA%\AmericasLauncher\config.json
$cfgPath = Join-Path $AppDataLauncherDir 'config.json'
if (Test-Path $cfgPath) {
    if (-not (Test-Path "$cfgPath.bak-v08")) {
        Copy-Item -LiteralPath $cfgPath -Destination "$cfgPath.bak-v08" -Force
    }
    $cfg = Get-Content -LiteralPath $cfgPath -Raw -Encoding UTF8 | ConvertFrom-Json
} else {
    $cfg = [pscustomobject]@{}
}

$defaults = [ordered]@{
    SelectedRunnerId  = 'larp-antigravity'
    UseRecommended    = $true
    SeriesS           = [pscustomobject]@{}
    ConsoleMode       = [pscustomobject]@{}
    RunnerGpu         = [pscustomobject]@{}
    InstalledVersions = [pscustomobject]@{}
}
foreach ($k in $defaults.Keys) {
    if (-not ($cfg.PSObject.Properties[$k])) {
        $cfg | Add-Member -NotePropertyName $k -NotePropertyValue $defaults[$k]
    }
}
$cfg.SelectedRunnerId = 'larp-antigravity'
$cfg.UseRecommended = $true

foreach ($pair in @(
    @('SeriesS', $true),
    @('ConsoleMode', 's'),
    @('RunnerGpu', $gpuVendor),
    @('InstalledVersions', 'v0.8.0')
)) {
    $mapObj = $cfg.($pair[0])
    if ($null -eq $mapObj) {
        $mapObj = [pscustomobject]@{}
        $cfg.($pair[0]) = $mapObj
    }
    if ($mapObj.PSObject.Properties['larp-antigravity']) {
        $mapObj.'larp-antigravity' = $pair[1]
    } else {
        $mapObj | Add-Member -NotePropertyName 'larp-antigravity' -NotePropertyValue $pair[1]
    }
    if ($mapObj.PSObject.Properties['larp-antigravity-v06']) {
        $mapObj.PSObject.Properties.Remove('larp-antigravity-v06')
    }
}

Write-Utf8NoBomJson -Path $cfgPath -Object $cfg
Write-Host "[5/5] runners.json & config.json berhasil diperbarui!" -ForegroundColor Green

# Cek hint nv-profile non-destruktif untuk pengguna NVIDIA
if ($gpuVendor -eq 'nvidia') {
    Write-Host ''
    Write-Host '[Info NVIDIA] Jika game crash setelah loading (exit -2005270523), jalankan sekali saja di PowerShell Administrator:' -ForegroundColor Yellow
    Write-Host "  & `"$installRoot\bin\larp.exe`" nv-profile --mb 1024" -ForegroundColor Gray
}

Write-Host ''
Write-Host 'SELESAI! Silakan buka AmericasLauncher dan pilih "Larp - Antigravity (v0.8)", lalu klik Launch.' -ForegroundColor Green
