<#
.SYNOPSIS
    Downloads and unpacks the bundled Mushaf dataset (quran-svg-elements v2.0.1, words bundle).

.DESCRIPTION
    The release archive is fetched from GitHub Releases
    (https://github.com/quran-ws/quran-svg-elements), verified against its
    published SHA-256 checksum, and only the files the app needs are copied to
    assets\mushaf:
      pages\NNN.svg                (604 Mushaf page SVGs)
      index\by-page\NNN.json       (604 per-page word indexes)
      index\pages.json
      index\surahs.json
      index\divisions.json
      VERSION.json, LICENSE, NOTICE.md

    The installer packages assets\mushaf as {app}\mushaf so Mushaf pages open
    offline immediately from local disk.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File tools\fetch_mushaf.ps1
    powershell -ExecutionPolicy Bypass -File tools\fetch_mushaf.ps1 -Force
#>
param(
    [switch]$Force
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$Version = "v2.0.1"
$AssetName = "quran-svg-elements-hafs-kfgqpc-words.tar.gz"
$BaseUrl = "https://github.com/quran-ws/quran-svg-elements/releases/download/$Version"
$Root = Split-Path -Parent $PSScriptRoot
$Target = Join-Path $Root "assets\mushaf"
$PageCount = 604

function Test-BundleComplete {
    param([string]$Dir)
    if (-not (Test-Path (Join-Path $Dir "pages\001.svg"))) { return $false }
    if (-not (Test-Path (Join-Path $Dir "pages\$('{0:D3}' -f $PageCount).svg"))) { return $false }
    if (-not (Test-Path (Join-Path $Dir "index\by-page\001.json"))) { return $false }
    if (-not (Test-Path (Join-Path $Dir "index\by-page\$('{0:D3}' -f $PageCount).json"))) { return $false }
    foreach ($name in @("pages.json", "surahs.json", "divisions.json")) {
        if (-not (Test-Path (Join-Path $Dir "index\$name"))) { return $false }
    }
    if (-not (Test-Path (Join-Path $Dir "VERSION.json"))) { return $false }
    $pages = @(Get-ChildItem (Join-Path $Dir "pages") -Filter "*.svg" -File -ErrorAction SilentlyContinue)
    $indexes = @(Get-ChildItem (Join-Path $Dir "index\by-page") -Filter "*.json" -File -ErrorAction SilentlyContinue)
    return ($pages.Count -eq $PageCount -and $indexes.Count -eq $PageCount)
}

if ((-not $Force) -and (Test-BundleComplete -Dir $Target)) {
    Write-Host "Mushaf bundle already present at $Target"
    exit 0
}

$work = Join-Path ([System.IO.Path]::GetTempPath()) "quran-svg-elements-$Version"
New-Item -ItemType Directory -Force -Path $work | Out-Null
$archive = Join-Path $work $AssetName
$checksumFile = Join-Path $work "$AssetName.sha256"

$curl = Get-Command curl.exe -ErrorAction SilentlyContinue
if (-not $curl) {
    throw "curl.exe was not found. It ships with Windows 10 1803+ and is required to download the Mushaf bundle."
}

Write-Host "Downloading $AssetName ($Version) ..."
& curl.exe -L --fail --retry 3 --retry-delay 2 -o $archive "$BaseUrl/$AssetName"
if ($LASTEXITCODE -ne 0) { throw "Failed to download $BaseUrl/$AssetName" }
& curl.exe -L --fail --retry 3 --retry-delay 2 -o $checksumFile "$BaseUrl/$AssetName.sha256"
if ($LASTEXITCODE -ne 0) { throw "Failed to download $BaseUrl/$AssetName.sha256" }

$expected = ((Get-Content -Raw -Path $checksumFile).Trim() -split "\s+")[0].ToLowerInvariant()
$actual = (Get-FileHash -Algorithm SHA256 -Path $archive).Hash.ToLowerInvariant()
if ($expected -notmatch "^[0-9a-f]{64}$") { throw "Unexpected checksum file format: $checksumFile" }
if ($actual -ne $expected) {
    throw "SHA-256 mismatch for $AssetName (expected $expected, got $actual)"
}
Write-Host "Checksum verified."

$extract = Join-Path $work "extract"
if (Test-Path $extract) { Remove-Item -Recurse -Force $extract }
New-Item -ItemType Directory -Force -Path $extract | Out-Null
Write-Host "Extracting archive ..."
& tar.exe -xzf $archive -C $extract
if ($LASTEXITCODE -ne 0) { throw "tar.exe failed to extract $archive" }

$bundleRoot = Get-ChildItem -Path $extract -Directory |
    Where-Object { Test-Path (Join-Path $_.FullName "pages") } |
    Select-Object -First 1
if (-not $bundleRoot) {
    $bundleRoot = Get-Item $extract
}
if (-not (Test-Path (Join-Path $bundleRoot.FullName "pages\001.svg"))) {
    throw "Unexpected archive layout: pages\001.svg was not found inside the extracted archive."
}

$staging = Join-Path $work "staging"
if (Test-Path $staging) { Remove-Item -Recurse -Force $staging }
New-Item -ItemType Directory -Force -Path (Join-Path $staging "pages") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $staging "index\by-page") | Out-Null

Copy-Item (Join-Path $bundleRoot.FullName "pages\*.svg") (Join-Path $staging "pages")
Copy-Item (Join-Path $bundleRoot.FullName "index\by-page\*.json") (Join-Path $staging "index\by-page")
foreach ($name in @("pages.json", "surahs.json", "divisions.json")) {
    Copy-Item (Join-Path $bundleRoot.FullName "index\$name") (Join-Path $staging "index\$name")
}
foreach ($name in @("VERSION.json", "LICENSE", "NOTICE.md")) {
    $source = Join-Path $bundleRoot.FullName $name
    if (Test-Path $source) {
        Copy-Item $source (Join-Path $staging $name)
    }
}
if (-not (Test-Path (Join-Path $staging "VERSION.json"))) {
    throw "Unexpected archive layout: VERSION.json was not found inside the extracted archive."
}

if (-not (Test-BundleComplete -Dir $staging)) {
    $pages = @(Get-ChildItem (Join-Path $staging "pages") -Filter "*.svg" -File)
    $indexes = @(Get-ChildItem (Join-Path $staging "index\by-page") -Filter "*.json" -File)
    throw "Bundle validation failed: found $($pages.Count) pages and $($indexes.Count) page indexes (expected $PageCount each)."
}

if (Test-Path $Target) { Remove-Item -Recurse -Force $Target }
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $Target) | Out-Null
Move-Item -Path $staging -Destination $Target

$sizeMb = [math]::Round(((Get-ChildItem -Recurse -File $Target | Measure-Object Length -Sum).Sum / 1MB), 1)
Write-Host "Mushaf bundle ready at $Target ($sizeMb MB)."
