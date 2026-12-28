# Changelog

## 2.4.4 — Real Concise Gharib Word Meanings Source

### Fixed
- Replaced `spa5k/tafsir_api`'s mislabeled `asseraj-fi-bayan-gharib-alquran` (which returned long tafsir paragraphs instead of vocabulary entries) with **real concise word meanings** from `meibassam/Quran-Data-JSON` (`gharib/ar/quranpedia-tafsir-2013/{surah:03}.json`, cached per surah offline) with fallback to `al-muyassar-fi-al-gharib`.
- Added automatic stale-cache detection (`looks_like_stale_tafsir`) so old tafsir paragraphs in `word_meanings` are automatically replaced without manually clearing the cache.
- Hardened `parse_gharib_entries` to strip Quran brackets/quotes around terms and strictly ignore long commentary paragraphs so only real unusual words highlight in **Gold** inside the ayah slide.

## 2.4.3 — Highlighted Gharib Words (Gold) & Simple Meanings in Ayah Slide Viewer

### Added
- **Gold highlighting for unusual (gharib) words** directly inside the SVG ayah slide (`src/quran_svg.rs`): matches `data-rasm-uthmani` word attributes against **السراج في بيان غريب القرآن** (after Arabic diacritic/hamza normalization) and recolors matching words in **Gold** (`theme.gold`) while keeping the rest of the ayah in crisp `theme.text`.
- **Simple word meanings strip** right underneath the slide in «استمع» (`src/ui/tabs.rs`): lists each unusual word in **Gold** next to its concise meaning, automatically hidden when an ayah has no gharib vocabulary entries.

## 2.4.2 — Ayah Slide Reflow Baseline & Scale Fix

### Fixed
- Fixed a baseline coordinate mismatch in `extract_reflow_tokens` (`src/quran_svg.rs`) where `ty * md` differed from the measured `usvg` bounding box, inflating line height by ~15x and making text appear tiny with excess vertical padding. Each original line now uses its exact measured `(line_top + line_bottom) * 0.5` midpoint.
- Improved line-count selection so short and medium ayahs stay cleanly on a single wide line in Full Screen instead of splitting prematurely.

## 2.4.1 — Dynamic SVG Reflow for Ayah Slides

### Added
- **Dynamic SVG Reflow** in the «استمع» ayah slide viewer (`rasterize_ayah_slide_reflow` in `src/quran_svg.rs`): parses each word (`<g class="word">`) and ayah-mark (`<g class="ayah-mark">`) directly from the slide SVG using `roxmltree` + `usvg::Tree`, measures exact bounding boxes, keeps the ayah-mark locked to the preceding word, prevents orphan single-word last lines, preserves exact diacritic spacing & baselines, and automatically picks the balanced line count & justification that best fills the current window size.

## 2.4.0 — Phase 3 Batch 1 (Live Radio, More Tafsirs, Fullscreen Grid, Nav Animation)

### Added
- **Live Quran Radio** strip at the top of «استمع»: direct live streams for **إذاعة القرآن الكريم (القاهرة)** and **إذاعة القرآن الكريم (السعودية)** with a one-click stop button.
- **Additional Arabic Tafsir Books** in the Mushaf ayah card (`spa5k/tafsir_api@v1.2.3`): المختصر, الميسّر, السعدي, ابن كثير, الطبري, القرطبي, and الجلالين, each cached locally per ayah.

### Improved
- **Fullscreen space utilization**: raised `CONTENT_MAX_WIDTH` from `820` to `1360` and expanded reciter grids to 3 columns on wide windows (`>= 1080px`).
- **Bottom navigation animations**: added smooth vertical icon lift, subtle scale boost, and a top accent indicator bar on the active tab.

## 2.3.0 — Phase 2 Complete (Ayah Slides & Pitch-Preserving Speed)

### Added
- **Synced Ayah Slides** in «استمع»: displays the bundled vector slide (`assets/mushaf/ayah_slides/{surah:03}/{ayah:03}.svg`) live with the active recitation, tinted to match the active theme, with a quick jump button to «المصحف».
- **Pitch-preserving playback speed**: added a zero-dependency Hann-windowed overlap-add (`PitchPreservingSource`) time-stretcher in `src/audio/player.rs` so changing speed (`0.5x`–`2.0x`) keeps the reciter's voice pitch natural (bypassed cleanly at `1.0x`).

## 2.2.1 — Repeat Popover Height & Word Meanings Spacing Fix

### Fixed
- Fixed the **Range** tab inside the repeat popover stretching to full screen height by giving the quick-set and preset chip rows an explicit `28px` height (`allocate_ui_with_layout`).
- Tightened vertical spacing between word-meaning entries in the Mushaf ayah card from `8px` to `2px`.

## 2.2.0 — Phase 2 Batch 2A (Memorization Range, Riwayah Compare, Word Meanings)

### Added
- **Riwayah comparison** in the Mushaf ayah card: preview any single ayah in another available ayah-by-ayah reciter/riwayah without changing the active reciter or listening settings.
- **Range repeat presets** in the repeat popover: one-click «From current» / «To current» shortcuts, quick repeat counts (`1x`, `3x`, `5x`, `7x`, `∞`), and total ayah span count.

### Changed
- **Word meanings first**: the Mushaf ayah card now opens on «معاني الكلمات» by default and formats `word: meaning` entries as compact rows instead of long paragraphs.

## 2.1.2 — Surah Action Alignment & Mushaf Page Counter Fix

### Fixed
- Aligned surah row action buttons flush to the end edge of each row using `left_tools` in `src/ui/tabs.rs`.
- Split the Mushaf page counter in both the top toolbar and the bottom navigation bar into separate tokens (`current`, `/`, `604`) so it always reads `177 / 604` instead of reversing in Arabic.

## 2.1.1 — Western Digits & Clean Flat Rows

### Changed
- Switched all numbers back to Western digits (`0-9`) across both Arabic and English while preserving proper reading order (never reversed in badges or inside Arabic sentences).
- Replaced heavy gray rounded boxes around list rows (`row_shell`: surahs, reciters, favorites, playlists, downloads) with clean borderless rows separated by a subtle hairline divider.

## 2.1.0 — Phase 2 Batch 1

### Added
- **Play next** and **Add to queue** actions on surah rows in «استمع» (`App::play_next`, `App::add_to_queue`, plus Arabic/English labels and toasts).

### Changed
- **Listen reciters list**: favorite recitations appear first, followed by a subtle divider bar, then the remaining reciters sorted alphabetically.
- **History tab**: replaced boxed cards around each surah with clean flat rows separated by light hairline dividers, sorted chronologically, and grouped into **Today / This Week / Older**.

## 2.0.2 — Phase 1 Scrollbar Fix

### Fixed
- Horizontal filter scrollbars (`filters-row`, `downloads-filters`, and `history-reciter-filter`) now lay out items at positive X coordinates inside `ScrollArea::horizontal()` (reversed visually in RTL, starting scrolled to the right edge), fixing the reversed scrolling bug in Arabic.

## 2.0.1 — Phase 1 Urgent Fixes

### Fixed
- Mushaf sync scroll no longer bounces up and down at the last ayah of a page (`target_y` is now clamped to `max_scroll_y`).
- Sync button now toggles directly ON/OFF (`toggle_mushaf_sync`) with the label centered inside its button rectangle.
- Removed the yellow background highlight box and border around the active synced ayah, keeping only the gold glyph coloring.
- Favoriting a recitation now tracks the unique recitation `id` instead of shared `display_name`, so selecting one recitation no longer favorites all recitations by the same reciter.
- Numbers now render in Arabic-Indic digits (`٠١٢٣٤٥٦٧٨٩`) in Arabic (RTL) and Western digits (`0-9`) in English (LTR).

## Unreleased

### Added
- New bottom-navigation tab **«المصحف»** — the sole Quran reading surface. It renders the 604-page Mushaf, supports surah/juz/page jumps, bookmarks, page zoom, theme palettes, reading focus mode, and optional recitation-follow sync.
- Bundled offline Mushaf dataset from `quran-ws/quran-svg-elements` v2.0.1 (`assets/mushaf/`): page SVGs, per-page word indexes, surah/juz/page index files, `VERSION.json`, `LICENSE`, and `NOTICE.md`. The Inno Setup installer now packages it under `{app}\mushaf` so pages open instantly with no internet.
- `tools/fetch_mushaf.ps1`: verifies the release SHA-256 and produces the bundle; `installer/build.ps1` runs it automatically when missing.
- Ayah card inside «المصحف»: text from the bundled Mushaf index, copy as Uthmani rasm, ayah navigation, and an optional **«التفسير»** button that reveals the existing tafsir/word-meanings panel only on demand.
- Hovering a word in the Mushaf page highlights it and shows its text; clicking an ayah opens its card.

### Changed
- «استمع» surah opens and playlist/favorite playback now switch to «المصحف» instead of a separate surah detail view; the old `surah_view` page was removed.
- Manual page/surah navigation disables recitation sync with a notice when recitation is active.
- Bottom navigation now has six tabs: استمع، المصحف، المفضلة، القوائم، السجل، التنزيلات.

## 2.0.0

### Fixed
- Fixed `egui 0.38.1` `E0308` compile error in `src/ui/surah_view.rs:1008` (`.frame(false)` -> `.frame(Frame::NONE)`).
- Cleared all 4 compiler warnings in `src/ui/player_bar.rs` and `src/ui/tabs.rs`.
- Fixed `try_auto_next()` bug in `src/app.rs` where `auto_play_next = false` still advanced when `auto_queue` was non-empty.
- Hardened `Settings::save()` so `settings.json` is not deleted before a successful rename unless required on Windows as a fallback.

### Added
- `settings.json` schema versioning (`SETTINGS_SCHEMA_VERSION = 2`) with automatic one-time `settings.v1.bak.json` backup on upgrade from v1.x.
- `src/api/tafsir.rs`: offline-cached Tafsir & Translation fetcher (`ar.muyassar`, `ar.jalalayn`, `en.sahih`) using the existing Al-Quran Cloud API v1 client.
- `src/ui/i18n.rs`: typed zero-allocation Arabic/English string lookup foundation.
- `.github/workflows/ci.yml`: automated Windows `rustfmt`, `clippy`, `test`, and release build checks.
- Bumped package, user-agent, and Inno Setup installer version to `2.0.0`.

### Removed
- Deleted unused legacy `src/ui/arabic_table.rs` (468 lines) and `tools/gen_arabic_table.py`, superseded by native `harfrust` shaping in `egui 0.38+`.

### Remaining (Requires Windows Rust toolchain + crates.io access)
- Add new external crates: `souvlaki` (Windows SMTC media keys), `tray-icon` (system tray), `winrt-toast` / `notify-rust` (playback notifications).
- Enable additional `symphonia` codecs (`aac`, `isomp4`, `ogg`, `vorbis`, `flac`) and implement dual-sink crossfade, gapless pre-buffering, and 5-band EQ.
- Refactor `src/app.rs`, `src/ui/tabs.rs`, `src/ui/player_bar.rs`, and `src/ui/surah_view.rs` into submodules with expanded integration tests.
