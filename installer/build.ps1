# Builds the release binary and packages it with Inno Setup.
# Usage:
#   powershell -ExecutionPolicy Bypass -File installer\build.ps1
#   powershell -ExecutionPolicy Bypass -File installer\build.ps1 -SkipBuild

param(
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

Push-Location $root
try {
    if (-not $SkipBuild) {
        cargo build --release
        if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed (exit code $LASTEXITCODE)" }
    }

    $exe = Join-Path $root "target\release\quran-stream.exe"
    if (-not (Test-Path $exe)) { throw "Release binary not found at $exe. Run without -SkipBuild first." }

    # The offline Mushaf dataset is large (~440 MB extracted), so fetch it only
    # when the working copy does not already have a complete bundle.
    $mushaf = Join-Path $root "assets\mushaf"
    $mushafComplete = (Test-Path (Join-Path $mushaf "pages\001.svg")) -and
        (Test-Path (Join-Path $mushaf "pages\604.svg")) -and
        (Test-Path (Join-Path $mushaf "index\by-page\001.json")) -and
        (Test-Path (Join-Path $mushaf "index\by-page\604.json")) -and
        (Test-Path (Join-Path $mushaf "VERSION.json"))
    if (-not $mushafComplete) {
        Write-Host "Offline Mushaf bundle is missing; downloading quran-svg-elements v2.0.1 ..."
        $fetch = Join-Path $root "tools\fetch_mushaf.ps1"
        & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $fetch
        if ($LASTEXITCODE -ne 0) {
            throw "Fetching the offline Mushaf bundle failed (exit code $LASTEXITCODE)."
        }
        if (-not (Test-Path (Join-Path $mushaf "pages\001.svg"))) {
            throw "Offline Mushaf bundle was not created at $mushaf."
        }
    }

    $candidates = @(
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "${env:ProgramFiles}\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    )
    $iscc = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $iscc) {
        throw "ISCC.exe (Inno Setup 6) was not found. Install it with: winget install JRSoftware.InnoSetup"
    }

    & $iscc (Join-Path $PSScriptRoot "quran-stream.iss")
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup compilation failed (exit code $LASTEXITCODE)" }

    $setup = Get-ChildItem (Join-Path $root "dist") -Filter "QuranStream-Setup-*.exe" |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    Write-Host ""
    Write-Host "Installer ready: $($setup.FullName) ($([math]::Round($setup.Length / 1MB, 2)) MB)"
}
finally {
    Pop-Location
}
