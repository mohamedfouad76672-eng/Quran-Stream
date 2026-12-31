# Quran Stream — `egui` on Android Patch (Exact Windows UI)

This patch lets your **exact existing Rust/egui Windows app (`v2.20.0`)** compile and run on Android **without rewriting a single screen**.

## What's changed (minimal & safe)
- **`Cargo.toml`**: Adds `[lib] crate-type = ["cdylib", "rlib"]`, keeps `native-tls` on Windows/desktop, switches `reqwest` to `rustls-tls` on Android, enables `eframe` `android-native-activity` feature, and adds `[package.metadata.android]` config.
- **`src/lib.rs`**: Shares all modules and exposes `android_main(...)` + `run_desktop()`.
- **`src/main.rs`**: Now calls `quran_stream::run_desktop()` (zero Windows behavior change).
- **`src/cache/mod.rs`**: Adds `set_android_data_dir()` so cache/settings save inside Android internal app storage.
- **`.github/workflows/android-egui-apk.yml`**: Builds an installable `arm64-v8a` APK automatically on GitHub Actions (temporarily moves `assets/mushaf` out if present so the APK stays small; Mushaf pages stream/cache on demand).

## How to apply (PowerShell 5.1)
Extract this zip anywhere and run:
```powershell
.\apply_patch.ps1 -ProjectDir "D:\Codes\New folder (3) - Copy"
```
Then confirm Windows still builds identically:
```powershell
cargo check
```

## How to build the APK
Push your project to GitHub → go to **Actions → Build Android APK (egui) → Run workflow** → download `QuranStream-egui-v2.20.0-arm64.apk`.
(First run compiles `resvg`, `rodio`, `rustls`, and `eframe` for Android, so expect ~10–15 minutes once; subsequent runs are cached and much faster.)
