@echo off
setlocal
title Larp - Antigravity v0.7 - Tambahkan ke AmericasLauncher

set "HERE=%~dp0"
if "%HERE:~-1%"=="\" set "HERE=%HERE:~0,-1%"

if exist "%HERE%\bin\install-americaslauncher.ps1" if exist "%HERE%\bin\larp.exe" (
    powershell -NoProfile -ExecutionPolicy Bypass -File "%HERE%\bin\install-americaslauncher.ps1" -SourceDir "%HERE%" %*
    goto :done
)

if exist "%HERE%\install-americaslauncher.ps1" if exist "%HERE%\bin\larp.exe" (
    powershell -NoProfile -ExecutionPolicy Bypass -File "%HERE%\install-americaslauncher.ps1" -SourceDir "%HERE%" %*
    goto :done
)

echo.
echo [Larp - Antigravity v0.7] Mengunduh paket prebuilt untuk dimasukkan ke AmericasLauncher Anda...
echo (Catatan: Pastikan AmericasLauncher sudah terpasang di PC Anda.)
echo.

powershell -NoProfile -ExecutionPolicy Bypass -Command ^
  "$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue';" ^
  "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12;" ^
  "$work=Join-Path $env:TEMP 'larp-antigravity-v07-setup';" ^
  "$zip=Join-Path $work 'larp-antigravity-v0.7-win64-FULL.zip';" ^
  "$sum=Join-Path $work 'SHA256SUMS-v0.7.txt';" ^
  "$ext=Join-Path $work 'extracted';" ^
  "if (Test-Path -LiteralPath $ext) { Remove-Item -LiteralPath $ext -Recurse -Force };" ^
  "New-Item -ItemType Directory -Force -Path $work | Out-Null;" ^
  "$base='https://github.com/mahmudintaginting2024/larp-antigravity/releases/download/v0.7';" ^
  "Write-Host '  1/3 Mengunduh SHA256SUMS-v0.7.txt...';" ^
  "(New-Object System.Net.WebClient).DownloadFile(\"$base/SHA256SUMS-v0.7.txt\", $sum);" ^
  "Write-Host '  2/3 Mengunduh larp-antigravity-v0.7-win64-FULL.zip (~128 MB)...';" ^
  "if (Get-Command curl.exe -ErrorAction SilentlyContinue) { & curl.exe -L --fail --progress-bar -o $zip \"$base/larp-antigravity-v0.7-win64-FULL.zip\"; if ($LASTEXITCODE -ne 0) { throw 'Download gagal.' } } else { (New-Object System.Net.WebClient).DownloadFile(\"$base/larp-antigravity-v0.7-win64-FULL.zip\", $zip) };" ^
  "$actual=(Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLower();" ^
  "$line=Get-Content -LiteralPath $sum | Where-Object { $_ -match 'larp-antigravity-v0\.7-win64-FULL\.zip' } | Select-Object -First 1;" ^
  "if (-not $line) { throw 'Checksum v0.7 tidak ditemukan di SHA256SUMS-v0.7.txt.' };" ^
  "$expected=($line.Trim() -split '\s+')[0].ToLower();" ^
  "if ($actual -ne $expected) { throw \"Verifikasi SHA-256 gagal! ($actual != $expected)\" };" ^
  "Write-Host '  3/3 SHA-256 cocok. Mengekstrak file...';" ^
  "Expand-Archive -LiteralPath $zip -DestinationPath $ext -Force;" ^
  "$ps1=Join-Path $ext 'bin\install-americaslauncher.ps1';" ^
  "if (-not (Test-Path -LiteralPath $ps1)) { throw 'install-americaslauncher.ps1 tidak ditemukan di dalam zip.' };" ^
  "& $ps1 -SourceDir $ext"

:done
echo.
if errorlevel 1 (
    echo Proses dibatalkan atau gagal. Periksa pesan di atas.
)
pause
