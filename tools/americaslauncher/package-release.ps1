#requires -Version 5.1
<#
.SYNOPSIS
    Packages clean, privacy-audited Windows x64 release archives for Larp - Antigravity.
.DESCRIPTION
    Builds:
      - larp-antigravity-<Version>-win64-FULL.zip   (standalone + 1-click AmericasLauncher package)
      - larp-antigravity-<Version>-win64-update.zip (lightweight binary/shader update preserving saves & cache)
      - SHA256SUMS-<Version>.txt
      - update.txt                                  (machine-readable release manifest)
      - BUILD.txt
    Strictly excludes personal data (data/, cache/, logs/, game-dir.txt, options.ini, controls.ini, larp.pdb)
    and runs an automated privacy scan over all staged text files before archiving.
#>
param(
    [string]$Version = 'v0.8',
    [string]$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path,
    [string]$ExePath,
    [string]$RuntimeSourceDir,
    [string]$OutDir
)

$ErrorActionPreference = 'Stop'

if (-not $ExePath) {
    $ExePath = Join-Path $RepoRoot 'target\release\larp.exe'
}
if (-not (Test-Path -LiteralPath $ExePath)) {
    throw "larp.exe not found at: $ExePath. Run 'cargo build --release -p larp' first."
}
if (-not $OutDir) {
    $OutDir = Join-Path $RepoRoot "dist\$Version"
}

$commit = (git -C $RepoRoot rev-parse --short HEAD).Trim()
$branch = (git -C $RepoRoot rev-parse --abbrev-ref HEAD).Trim()
$builtUtc = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
$exeHash = (Get-FileHash -LiteralPath $ExePath -Algorithm SHA256).Hash.ToLower()

$stageRoot = Join-Path $OutDir '_stage'
$fullStage = Join-Path $stageRoot 'full'
$updStage  = Join-Path $stageRoot 'update'

if (Test-Path -LiteralPath $stageRoot) { Remove-Item -LiteralPath $stageRoot -Recurse -Force }
New-Item -ItemType Directory -Force -Path $OutDir, (Join-Path $fullStage 'bin'), (Join-Path $updStage 'bin') | Out-Null

# 1. Core binary (never include larp.pdb in user release zips)
Copy-Item -LiteralPath $ExePath -Destination (Join-Path $fullStage 'bin\larp.exe') -Force
Copy-Item -LiteralPath $ExePath -Destination (Join-Path $updStage 'bin\larp.exe') -Force

# 2. AmericasLauncher 1-click installer & docs
$alDir = Join-Path $RepoRoot 'tools\americaslauncher'
Copy-Item -LiteralPath (Join-Path $alDir 'Add-to-AmericasLauncher.cmd') -Destination (Join-Path $fullStage 'Add-to-AmericasLauncher.cmd') -Force
Copy-Item -LiteralPath (Join-Path $alDir 'install-americaslauncher.ps1') -Destination (Join-Path $fullStage 'bin\install-americaslauncher.ps1') -Force
Copy-Item -LiteralPath (Join-Path $alDir 'install-americaslauncher.ps1') -Destination (Join-Path $updStage 'bin\install-americaslauncher.ps1') -Force
Copy-Item -LiteralPath (Join-Path $alDir 'Add-to-AmericasLauncher.cmd') -Destination (Join-Path $OutDir 'Add-to-AmericasLauncher.cmd') -Force

foreach ($doc in @('README.md', 'LICENSE')) {
    $p = Join-Path $RepoRoot $doc
    if (Test-Path -LiteralPath $p) {
        Copy-Item -LiteralPath $p -Destination (Join-Path $fullStage $doc) -Force
    }
}
$exampleControls = Join-Path $RepoRoot 'docs\controls.example.ini'
if (Test-Path -LiteralPath $exampleControls) {
    Copy-Item -LiteralPath $exampleControls -Destination (Join-Path $fullStage 'controls.example.ini') -Force
}

# 3. Optional runtime support folders (D3D12, dlss, fsr, shader-replace, launcher wrappers, MSVC CRT)
if ($RuntimeSourceDir -and (Test-Path -LiteralPath $RuntimeSourceDir)) {
    foreach ($sub in @('D3D12', 'dlss', 'fsr', 'shader-replace')) {
        $srcSub = Join-Path $RuntimeSourceDir "bin\$sub"
        if (Test-Path -LiteralPath $srcSub) {
            Copy-Item -LiteralPath $srcSub -Destination (Join-Path $fullStage "bin\$sub") -Recurse -Force
            if ($sub -eq 'shader-replace') {
                Copy-Item -LiteralPath $srcSub -Destination (Join-Path $updStage "bin\$sub") -Recurse -Force
            }
        }
    }
    foreach ($binFile in @('configure.ps1', 'launch.ps1', 'msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll')) {
        $srcFile = Join-Path $RuntimeSourceDir "bin\$binFile"
        if (Test-Path -LiteralPath $srcFile) {
            Copy-Item -LiteralPath $srcFile -Destination (Join-Path $fullStage "bin\$binFile") -Force
        }
    }
    foreach ($rootFile in @('configure.cmd', 'series-s.cmd', 'series-x.cmd')) {
        $srcFile = Join-Path $RuntimeSourceDir $rootFile
        if (Test-Path -LiteralPath $srcFile) {
            Copy-Item -LiteralPath $srcFile -Destination (Join-Path $fullStage $rootFile) -Force
        }
    }
}

# 4. BUILD.txt provenance metadata
$buildTxt = @"
Larp - Antigravity $Version
Commit    : $commit
Branch    : $branch
Built UTC : $builtUtc
Target    : x86_64-pc-windows-msvc (release)
larp.exe  : sha256:$exeHash
Repo      : https://github.com/Kuda-Gara25/larp-antigravity
"@
[System.IO.File]::WriteAllText((Join-Path $fullStage 'BUILD.txt'), $buildTxt, (New-Object System.Text.UTF8Encoding($false)))
[System.IO.File]::WriteAllText((Join-Path $updStage 'BUILD.txt'), $buildTxt, (New-Object System.Text.UTF8Encoding($false)))

# 5. Automated privacy & hygiene gate on all staged text files
$forbiddenPatterns = @(
    'C:\\Users\\[A-Za-z0-9._-]+\\'
)
$textExts = @('.cmd', '.bat', '.ps1', '.txt', '.md', '.ini', '.json', '.hlsl', '.toml')
$stagedFiles = Get-ChildItem -Path $stageRoot -Recurse -File
foreach ($f in $stagedFiles) {
    if ($f.Extension.ToLower() -eq '.pdb' -or $f.Name -in @('game-dir.txt', 'options.ini', 'controls.ini')) {
        throw "Hygiene check failed: disallowed file staged: $($f.FullName)"
    }
    if ($textExts -contains $f.Extension.ToLower()) {
        $content = Get-Content -LiteralPath $f.FullName -Raw -ErrorAction SilentlyContinue
        if ($content) {
            foreach ($pat in $forbiddenPatterns) {
                if ($content -match $pat) {
                    if ($Matches[0] -notmatch 'C:\\Users\\(<user>|Alice|someone|Smith)') {
                        throw "Privacy check failed in $($f.FullName): matched '$($Matches[0])'"
                    }
                }
            }
        }
    }
}
Write-Host "[OK] Privacy & hygiene scan passed ($($stagedFiles.Count) staged files)." -ForegroundColor Green

# 6. Create ZIP archives
$fullZip = Join-Path $OutDir "larp-antigravity-$Version-win64-FULL.zip"
$updZip  = Join-Path $OutDir "larp-antigravity-$Version-win64-update.zip"
foreach ($z in @($fullZip, $updZip)) {
    if (Test-Path -LiteralPath $z) { Remove-Item -LiteralPath $z -Force }
}

Compress-Archive -Path (Join-Path $fullStage '*') -DestinationPath $fullZip -CompressionLevel Optimal
Compress-Archive -Path (Join-Path $updStage '*') -DestinationPath $updZip -CompressionLevel Optimal

# 7. Generate SHA256SUMS-<Version>.txt and update.txt
$hashTargets = @(
    $fullZip,
    $updZip,
    (Join-Path $OutDir 'Add-to-AmericasLauncher.cmd')
)
$sumLines = foreach ($t in $hashTargets) {
    $h = (Get-FileHash -LiteralPath $t -Algorithm SHA256).Hash.ToLower()
    "$h  $(Split-Path -Leaf $t)"
}
$sumPath = Join-Path $OutDir "SHA256SUMS-$Version.txt"
[System.IO.File]::WriteAllText($sumPath, ($sumLines -join "`n") + "`n", (New-Object System.Text.UTF8Encoding($false)))

$fullHash = (Get-FileHash -LiteralPath $fullZip -Algorithm SHA256).Hash.ToLower()
$updHash  = (Get-FileHash -LiteralPath $updZip -Algorithm SHA256).Hash.ToLower()
$updateTxt = @"
version=$Version
commit=$commit
released_utc=$builtUtc
full_url=https://github.com/Kuda-Gara25/larp-antigravity/releases/download/$Version/larp-antigravity-$Version-win64-FULL.zip
full_sha256=$fullHash
update_url=https://github.com/Kuda-Gara25/larp-antigravity/releases/download/$Version/larp-antigravity-$Version-win64-update.zip
update_sha256=$updHash
checksums_url=https://github.com/Kuda-Gara25/larp-antigravity/releases/download/$Version/SHA256SUMS-$Version.txt
"@
[System.IO.File]::WriteAllText((Join-Path $OutDir 'update.txt'), $updateTxt, (New-Object System.Text.UTF8Encoding($false)))

Remove-Item -LiteralPath $stageRoot -Recurse -Force
Write-Host "[DONE] Release artifacts created in $OutDir" -ForegroundColor Cyan
Get-ChildItem -LiteralPath $OutDir | Format-Table Name, Length -AutoSize
