param(
    [string]$ProjectDir = "D:\Codes\New folder (3) - Copy"
)

$ErrorActionPreference = "Stop"
if (-not (Test-Path "$ProjectDir\Cargo.toml")) {
    throw "Cargo.toml not found in $ProjectDir"
}

$patchDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$backupDir = Join-Path $ProjectDir "_backup_before_egui_android"
New-Item -ItemType Directory -Path $backupDir -Force | Out-Null

foreach ($rel in @("Cargo.toml", "src\main.rs", "src\cache\mod.rs")) {
    $src = Join-Path $ProjectDir $rel
    if (Test-Path $src) {
        $dst = Join-Path $backupDir $rel
        New-Item -ItemType Directory -Path (Split-Path -Parent $dst) -Force | Out-Null
        Copy-Item $src $dst -Force
    }
}

Copy-Item "$patchDir\Cargo.toml" "$ProjectDir\Cargo.toml" -Force
Copy-Item "$patchDir\src\lib.rs" "$ProjectDir\src\lib.rs" -Force
Copy-Item "$patchDir\src\main.rs" "$ProjectDir\src\main.rs" -Force
Copy-Item "$patchDir\src\cache\mod.rs" "$ProjectDir\src\cache\mod.rs" -Force

New-Item -ItemType Directory -Path "$ProjectDir\.github\workflows" -Force | Out-Null
Copy-Item "$patchDir\.github\workflows\android-egui-apk.yml" "$ProjectDir\.github\workflows\android-egui-apk.yml" -Force

Write-Host "Patch applied cleanly! Backup saved to: $backupDir" -ForegroundColor Green
Write-Host "Verify Windows build still works: cargo check" -ForegroundColor Cyan
