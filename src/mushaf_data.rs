//! Offline Mushaf dataset loader for `quran-ws/quran-svg-elements` v2.0.1.
//!
//! The app ships the release files next to the executable under
//! `<exe dir>/mushaf/` (see `tools/fetch_mushaf.ps1` and the Inno Setup
//! script). During development the same layout is read from
//! `assets/mushaf/`. If the bundle is absent (for example a bare `cargo run`
//! before running the fetch script) the legacy cache directory is used and
//! the SVG worker falls back to downloading from the official CDN mirror.
//!
//! Layout (identical to the GitHub release archive):
//! * `pages/NNN.svg` — 604 full-page Mushaf SVGs
//! * `index/by-page/NNN.json` — per-page word boxes + text
//! * `index/pages.json`, `index/surahs.json`, `index/divisions.json`

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::cache::cache_dir;
use crate::data::ayah_count;
use crate::quran_svg::{REPO_VERSION, TOTAL_MUSHAF_PAGES, juz_start_page, surah_start_page};

pub const DEFAULT_VIEWBOX_WIDTH: f32 = 345.0;
pub const DEFAULT_VIEWBOX_HEIGHT: f32 = 550.0;

/// Supported Mushaf riwayah editions.
///
/// * `Hafs` is bundled completely offline from `quran-ws/quran-svg-elements` v2.0.1.
/// * `Warsh`, `Qalon`, `Shubah`, and `Douri` are fetched page-by-page on demand
///   from `quran-ws/quran-svg` and cached permanently under `%APPDATA%\QuranStream\cache\svg\riwayat\`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum MushafEdition {
    #[default]
    Hafs,
    Warsh,
    Qalon,
    Shubah,
    Douri,
}

impl MushafEdition {
    pub fn from_riwayah(riwayah: Option<&str>) -> Self {
        let Some(raw) = riwayah else {
            return Self::Hafs;
        };
        // Strip Arabic diacritics/tashkeel so strings like "وَرْش عَن نَافِع" match cleanly.
        let norm: String = raw
            .trim()
            .chars()
            .filter(|&ch| {
                !matches!(
                    ch,
                    '\u{0610}'..='\u{061A}'
                        | '\u{064B}'..='\u{065F}'
                        | '\u{0670}'
                        | '\u{06D6}'..='\u{06ED}'
                        | '\u{0640}'
                )
            })
            .map(|ch| match ch {
                'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
                'ة' => 'ه',
                'ى' => 'ي',
                c => c.to_ascii_lowercase(),
            })
            .collect();
        if norm.contains("ورش") || norm.contains("warsh") {
            Self::Warsh
        } else if norm.contains("قالون")
            || norm.contains("qalon")
            || norm.contains("qaloon")
            || norm.contains("qalun")
        {
            Self::Qalon
        } else if norm.contains("شعبه")
            || norm.contains("shubah")
            || norm.contains("shu'bah")
            || norm.contains("shoba")
        {
            Self::Shubah
        } else if (norm.contains("دوري") && !norm.contains("كسائي"))
            || norm.contains("douri")
            || norm.contains("duri")
        {
            Self::Douri
        } else {
            Self::Hafs
        }
    }

    pub const fn is_hafs(self) -> bool {
        matches!(self, Self::Hafs)
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Hafs => "hafs",
            Self::Warsh => "warsh",
            Self::Qalon => "qalon",
            Self::Shubah => "shubah",
            Self::Douri => "douri",
        }
    }

    pub const fn arabic_name(self) -> &'static str {
        match self {
            Self::Hafs => "حفص عن عاصم",
            Self::Warsh => "ورش عن نافع",
            Self::Qalon => "قالون عن نافع",
            Self::Shubah => "شعبة عن عاصم",
            Self::Douri => "الدوري عن أبي عمرو",
        }
    }

    pub fn display_name(self) -> &'static str {
        if crate::ui::i18n::is_rtl() {
            self.arabic_name()
        } else {
            match self {
                Self::Hafs => "Hafs 'an 'Asim",
                Self::Warsh => "Warsh 'an Nafi'",
                Self::Qalon => "Qaloon 'an Nafi'",
                Self::Shubah => "Shu'bah 'an 'Asim",
                Self::Douri => "Al-Douri 'an Abi 'Amr",
            }
        }
    }

    pub fn svg_url(self, page: u16) -> String {
        format!(
            "https://raw.githubusercontent.com/quran-ws/quran-svg/main/mushafs/{}/kfqc/svg/{page:03}.svg",
            self.slug()
        )
    }

    pub fn json_url(self, page: u16) -> String {
        format!(
            "https://raw.githubusercontent.com/quran-ws/quran-svg/main/mushafs/{}/kfqc/json/{page:03}.json",
            self.slug()
        )
    }
}

/// Normalized click/highlight box for an ayah fragment on a Mushaf page SVG.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PageAyahHitbox {
    pub surah: u8,
    pub ayah: u16,
    /// Normalized `[min_x, min_y, max_x, max_y]` within the page image (`0.0..=1.0`).
    pub rect: [f32; 4],
}

/// A single addressable word from `index/by-page/NNN.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct PageWord {
    pub surah: u8,
    pub ayah: u16,
    pub line: u16,
    /// Normalized `[min_x, min_y, max_x, max_y]` within the page image.
    pub rect: [f32; 4],
    /// Printed Madani text form (`qpc`) for display.
    pub text: String,
    /// Uthmani text form (`rasm_uthmani`) used for copying the ayah.
    pub uthmani: String,
}

/// Parsed per-page word index plus merged per-line ayah hitboxes.
#[derive(Clone, Debug, Default)]
pub struct PageWords {
    pub words: Vec<PageWord>,
    pub hitboxes: Vec<PageAyahHitbox>,
}

impl PageWords {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let raw: RawPageWords = serde_json::from_slice(bytes).ok()?;
        let (vb_x, vb_y, vb_w, vb_h) = raw
            .view_box
            .as_deref()
            .and_then(parse_view_box)
            .unwrap_or((0.0, 0.0, DEFAULT_VIEWBOX_WIDTH, DEFAULT_VIEWBOX_HEIGHT));
        let mut words = Vec::with_capacity(raw.words.len());
        for item in &raw.words {
            let Some((surah, ayah)) = parse_ayah_key(&item.ayah_key) else {
                continue;
            };
            if item.box_.len() != 4 || vb_w <= 0.0 || vb_h <= 0.0 {
                continue;
            }
            let (x0, x1) = (
                item.box_[0].min(item.box_[2]),
                item.box_[0].max(item.box_[2]),
            );
            let (y0, y1) = (
                item.box_[1].min(item.box_[3]),
                item.box_[1].max(item.box_[3]),
            );
            let rect = [
                ((x0 - vb_x) / vb_w).clamp(0.0, 1.0),
                ((y0 - vb_y) / vb_h).clamp(0.0, 1.0),
                ((x1 - vb_x) / vb_w).clamp(0.0, 1.0),
                ((y1 - vb_y) / vb_h).clamp(0.0, 1.0),
            ];
            if rect[2] <= rect[0] || rect[3] <= rect[1] {
                continue;
            }
            let text = if item.qpc.trim().is_empty() {
                item.rasm_uthmani.clone()
            } else {
                item.qpc.clone()
            };
            let uthmani = if item.rasm_uthmani.trim().is_empty() {
                text.clone()
            } else {
                item.rasm_uthmani.clone()
            };
            words.push(PageWord {
                surah,
                ayah,
                line: item.line,
                rect,
                text,
                uthmani,
            });
        }
        let hitboxes = build_line_hitboxes(&words, vb_w, vb_h);
        Some(Self { words, hitboxes })
    }

    /// Smallest word box under a normalized pointer position, with a little
    /// tolerance so hovering between strokes still picks the intended word.
    pub fn word_at(&self, u: f32, v: f32) -> Option<&PageWord> {
        let mut best: Option<(f32, &PageWord)> = None;
        for word in &self.words {
            let [x0, y0, x1, y1] = word.rect;
            let hit = if u >= x0 && u <= x1 && v >= y0 && v <= y1 {
                true
            } else {
                let pad_x = 0.004;
                let pad_y = 0.003;
                u >= x0 - pad_x && u <= x1 + pad_x && v >= y0 - pad_y && v <= y1 + pad_y
            };
            if hit {
                let area = (x1 - x0) * (y1 - y0);
                if best.is_none_or(|(best_area, _)| area < best_area) {
                    best = Some((area, word));
                }
            }
        }
        best.map(|(_, word)| word)
    }

    /// Joined printed text of an ayah on this page (display form).
    pub fn ayah_display_text(&self, surah: u8, ayah: u16) -> Option<String> {
        join_ayah_words(self.words.iter(), surah, ayah, |word| &word.text)
    }

    /// Joined Uthmani text of an ayah on this page (copy form).
    pub fn ayah_copy_text(&self, surah: u8, ayah: u16) -> Option<String> {
        join_ayah_words(self.words.iter(), surah, ayah, |word| &word.uthmani)
    }
}

fn join_ayah_words<'a>(
    words: impl Iterator<Item = &'a PageWord>,
    surah: u8,
    ayah: u16,
    pick: impl Fn(&PageWord) -> &str,
) -> Option<String> {
    let mut out = String::new();
    for word in words.filter(|word| word.surah == surah && word.ayah == ayah) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(pick(word));
    }
    (!out.is_empty()).then_some(out)
}

fn build_line_hitboxes(words: &[PageWord], vb_w: f32, vb_h: f32) -> Vec<PageAyahHitbox> {
    let mut lines: HashMap<(u8, u16, u16), [f32; 4]> = HashMap::new();
    for word in words {
        let entry = lines
            .entry((word.surah, word.ayah, word.line))
            .or_insert(word.rect);
        entry[0] = entry[0].min(word.rect[0]);
        entry[1] = entry[1].min(word.rect[1]);
        entry[2] = entry[2].max(word.rect[2]);
        entry[3] = entry[3].max(word.rect[3]);
    }
    let pad_x = (2.2 / vb_w.max(1.0)).max(0.004);
    let pad_y = (1.8 / vb_h.max(1.0)).max(0.002);
    let mut out: Vec<PageAyahHitbox> = lines
        .into_iter()
        .map(|((surah, ayah, _line), [x0, y0, x1, y1])| PageAyahHitbox {
            surah,
            ayah,
            rect: [
                (x0 - pad_x).clamp(0.0, 1.0),
                (y0 - pad_y).clamp(0.0, 1.0),
                (x1 + pad_x).clamp(0.0, 1.0),
                (y1 + pad_y).clamp(0.0, 1.0),
            ],
        })
        .collect();
    out.sort_by_key(|hitbox| (hitbox.surah, hitbox.ayah, hitbox.rect[1].to_bits()));
    out
}

fn parse_view_box(text: &str) -> Option<(f32, f32, f32, f32)> {
    let nums: Vec<f32> = text
        .split(|ch: char| ch.is_whitespace() || ch == ',')
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<f32>().ok())
        .collect();
    if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
        Some((nums[0], nums[1], nums[2], nums[3]))
    } else {
        None
    }
}

pub fn ayah_key(surah: u8, ayah: u16) -> u32 {
    surah as u32 * 1000 + ayah as u32
}

pub fn parse_ayah_key(text: &str) -> Option<(u8, u16)> {
    let (surah, ayah) = text.trim().split_once(':')?;
    Some((surah.parse().ok()?, ayah.parse().ok()?))
}

#[derive(Deserialize)]
struct RawPageWords {
    #[serde(default)]
    words: Vec<RawWord>,
    #[serde(default)]
    view_box: Option<String>,
}

#[derive(Deserialize)]
struct RawWord {
    #[serde(default)]
    ayah_key: String,
    #[serde(rename = "box", default)]
    box_: Vec<f32>,
    #[serde(default)]
    line: u16,
    #[serde(default)]
    qpc: String,
    #[serde(default)]
    rasm_uthmani: String,
}

// ---------------------------------------------------------------------------
// Repository indexes (surahs, divisions, pages)
// ---------------------------------------------------------------------------

/// Compact page record used by the SVG worker and by [`MushafIndex`].
#[derive(Clone, Debug)]
pub struct PageRange {
    pub page: u16,
    pub surahs: Vec<u8>,
    pub first: (u8, u16),
    pub last: (u8, u16),
}

#[derive(Deserialize)]
struct RawPagesFile {
    #[serde(default)]
    pages: Vec<RawPage>,
}

#[derive(Deserialize)]
struct RawPage {
    page: u16,
    #[serde(default)]
    surahs: Vec<u8>,
    #[serde(default)]
    first_ayah: String,
    #[serde(default)]
    last_ayah: String,
}

/// Parse `index/pages.json` into compact page ranges (invalid rows skipped).
pub fn parse_pages_index(bytes: &[u8]) -> Option<Vec<PageRange>> {
    let raw: RawPagesFile = serde_json::from_slice(bytes).ok()?;
    let mut pages = Vec::with_capacity(raw.pages.len());
    for item in raw.pages {
        let (Some(first), Some(last)) = (
            parse_ayah_key(&item.first_ayah),
            parse_ayah_key(&item.last_ayah),
        ) else {
            continue;
        };
        pages.push(PageRange {
            page: item.page,
            surahs: item.surahs,
            first,
            last,
        });
    }
    (!pages.is_empty()).then_some(pages)
}

/// Offline lookup tables built from the release indexes, with the standard
/// Madani Mushaf constants as fallbacks when a file is unavailable.
#[derive(Clone, Debug)]
pub struct MushafIndex {
    surah_starts: [u16; 114],
    juz_starts: [u16; 30],
    ayah_pages: HashMap<u32, u16>,
}

impl Default for MushafIndex {
    fn default() -> Self {
        let mut surah_starts = [1u16; 114];
        for (i, slot) in surah_starts.iter_mut().enumerate() {
            *slot = surah_start_page((i + 1) as u8);
        }
        let mut juz_starts = [1u16; 30];
        for (i, slot) in juz_starts.iter_mut().enumerate() {
            *slot = juz_start_page((i + 1) as u8);
        }
        Self {
            surah_starts,
            juz_starts,
            ayah_pages: HashMap::new(),
        }
    }
}

impl MushafIndex {
    /// Load `index/surahs.json`, `index/divisions.json` and `index/pages.json`
    /// from the first local root that has them (bundle first, then cache).
    pub fn load(roots: &LocalRoots) -> Self {
        let mut index = Self::default();
        if let Some(bytes) = roots.read("index/surahs.json") {
            index.apply_surahs(&bytes);
        }
        if let Some(bytes) = roots.read("index/divisions.json") {
            index.apply_divisions(&bytes);
        }
        if let Some(bytes) = roots.read("index/pages.json") {
            index.apply_pages(&bytes);
        }
        index
    }

    pub fn apply_surahs(&mut self, bytes: &[u8]) -> bool {
        #[derive(Deserialize)]
        struct RawSurahs {
            #[serde(default)]
            surahs: Vec<RawSurah>,
        }
        #[derive(Deserialize)]
        struct RawSurah {
            number: u8,
            #[serde(default)]
            pages: Vec<u16>,
        }
        let Ok(raw) = serde_json::from_slice::<RawSurahs>(bytes) else {
            return false;
        };
        let mut changed = false;
        for surah in raw.surahs {
            if !(1..=114).contains(&surah.number) || surah.pages.len() < 2 {
                continue;
            }
            let start = surah.pages[0].clamp(1, TOTAL_MUSHAF_PAGES);
            if start >= 1 {
                self.surah_starts[(surah.number - 1) as usize] = start;
                changed = true;
            }
        }
        changed
    }

    pub fn apply_divisions(&mut self, bytes: &[u8]) -> bool {
        #[derive(Deserialize)]
        struct RawDivisions {
            #[serde(default)]
            juz: Vec<RawJuz>,
        }
        #[derive(Deserialize)]
        struct RawJuz {
            juz: u8,
            page: u16,
        }
        let Ok(raw) = serde_json::from_slice::<RawDivisions>(bytes) else {
            return false;
        };
        let mut changed = false;
        for juz in raw.juz {
            if (1..=30).contains(&juz.juz) && (1..=TOTAL_MUSHAF_PAGES).contains(&juz.page) {
                self.juz_starts[(juz.juz - 1) as usize] = juz.page;
                changed = true;
            }
        }
        changed
    }

    pub fn apply_pages(&mut self, bytes: &[u8]) -> bool {
        let Some(pages) = parse_pages_index(bytes) else {
            return false;
        };
        let mut map = HashMap::new();
        for page in &pages {
            if page.surahs.is_empty() {
                continue;
            }
            let last_idx = page.surahs.len() - 1;
            for (idx, &surah) in page.surahs.iter().enumerate() {
                if idx > 0 && page.surahs[..idx].contains(&surah) {
                    continue;
                }
                let Some(total) = ayah_count(surah) else {
                    continue;
                };
                let start = if idx == 0 && page.first.0 == surah {
                    page.first.1.clamp(1, total)
                } else {
                    1
                };
                let end = if idx == last_idx && page.last.0 == surah {
                    page.last.1.clamp(1, total)
                } else {
                    total
                };
                for ayah in start..=end {
                    map.insert(ayah_key(surah, ayah), page.page);
                }
            }
        }
        if map.is_empty() {
            return false;
        }
        self.ayah_pages = map;
        true
    }

    pub fn surah_start_page(&self, surah: u8) -> u16 {
        if (1..=114).contains(&surah) {
            self.surah_starts[(surah - 1) as usize]
        } else {
            1
        }
    }

    pub fn juz_start_page(&self, juz: u8) -> u16 {
        let idx = (juz.clamp(1, 30) - 1) as usize;
        self.juz_starts[idx]
    }

    pub fn juz_for_page(&self, page: u16) -> u8 {
        let page = page.clamp(1, TOTAL_MUSHAF_PAGES);
        let mut juz = 1u8;
        for (i, &start) in self.juz_starts.iter().enumerate() {
            if page >= start {
                juz = (i + 1) as u8;
            } else {
                break;
            }
        }
        juz
    }

    pub fn surah_for_page(&self, page: u16) -> u8 {
        let page = page.clamp(1, TOTAL_MUSHAF_PAGES);
        let mut surah = 1u8;
        for (i, &start) in self.surah_starts.iter().enumerate() {
            if page >= start {
                surah = (i + 1) as u8;
            } else {
                break;
            }
        }
        surah
    }

    pub fn page_for_ayah(&self, surah: u8, ayah: u16) -> Option<u16> {
        self.ayah_pages.get(&ayah_key(surah, ayah)).copied()
    }
}

// ---------------------------------------------------------------------------
// Local roots
// ---------------------------------------------------------------------------

/// `<exe dir>/mushaf` first, then the workspace `assets/mushaf` for dev runs.
pub fn bundled_dir() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("mushaf"));
    }
    candidates.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join("mushaf"),
    );
    candidates.into_iter().find(|dir| {
        dir.join("pages").join("001.svg").is_file()
            && dir.join("index").join("pages.json").is_file()
    })
}

#[derive(Clone, Debug)]
pub struct LocalRoots {
    pub bundle: Option<PathBuf>,
    pub cache: PathBuf,
}

impl LocalRoots {
    pub fn locate() -> Self {
        Self {
            bundle: bundled_dir(),
            cache: cache_dir().join("svg").join(REPO_VERSION),
        }
    }

    /// Read a repository-relative file from the bundle, falling back to the
    /// legacy cache directory (`%APPDATA%\QuranStream\cache\svg\v2.0.1`).
    pub fn read(&self, rel: &str) -> Option<Vec<u8>> {
        if let Some(bundle) = &self.bundle
            && let Ok(bytes) = fs::read(join_rel(bundle, rel))
        {
            return Some(bytes);
        }
        if rel == "index/pages.json"
            && let Ok(bytes) = fs::read(self.cache.join("index-pages.json"))
        {
            return Some(bytes);
        }
        fs::read(join_rel(&self.cache, rel)).ok()
    }

    /// Write destination inside the writable cache directory.
    pub fn cache_path(&self, rel: &str) -> PathBuf {
        if rel == "index/pages.json" {
            self.cache.join("index-pages.json")
        } else {
            join_rel(&self.cache, rel)
        }
    }
}

fn join_rel(root: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_WORDS: &[u8] = br#"{
        "box_space":"viewBox units of pages/001.svg",
        "page":1,
        "view_box":"0 0 345 550",
        "words":[
            {"ayah_key":"1:1","box":[197.35,227.46,231.85,242.12],"line":2,"qpc":"a1","rasm_uthmani":"u1","w":1},
            {"ayah_key":"1:1","box":[185.33,219.36,200.18,239.21],"line":2,"qpc":"a2","rasm_uthmani":"u2","w":2},
            {"ayah_key":"1:2","box":[213.09,249.11,254.63,266.4],"line":3,"qpc":"a3","rasm_uthmani":"u3","w":1}
        ]
    }"#;

    #[test]
    fn parses_words_and_builds_line_hitboxes() {
        let page = PageWords::parse(SAMPLE_WORDS).expect("sample parses");
        assert_eq!(page.words.len(), 3);
        assert_eq!(page.words[0].surah, 1);
        assert_eq!(page.words[0].ayah, 1);
        // Two words of 1:1 share line 2 and merge into a single hitbox.
        let ayah1: Vec<_> = page.hitboxes.iter().filter(|hb| hb.ayah == 1).collect();
        assert_eq!(ayah1.len(), 1);
        let [x0, y0, x1, y1] = ayah1[0].rect;
        assert!(x0 < 185.33 / 345.0 && x1 > 231.85 / 345.0);
        assert!(y0 < 219.36 / 550.0 && y1 > 242.12 / 550.0);
        assert_eq!(page.hitboxes.iter().filter(|hb| hb.ayah == 2).count(), 1);
    }

    #[test]
    fn finds_word_and_joins_ayah_text() {
        let page = PageWords::parse(SAMPLE_WORDS).expect("sample parses");
        let mid = page.words[0].rect;
        let hit = page
            .word_at((mid[0] + mid[2]) * 0.5, (mid[1] + mid[3]) * 0.5)
            .expect("word hit");
        assert_eq!(hit.ayah, 1);
        assert_eq!(page.ayah_display_text(1, 1).as_deref(), Some("a1 a2"));
        assert_eq!(page.ayah_copy_text(1, 1).as_deref(), Some("u1 u2"));
        assert_eq!(page.ayah_display_text(1, 9), None);
    }

    #[test]
    fn parses_repository_indexes() {
        let pages = br#"{
            "pages":[
                {"page":1,"surahs":[1],"first_ayah":"1:1","last_ayah":"1:7"},
                {"page":2,"surahs":[2],"first_ayah":"2:1","last_ayah":"2:5"},
                {"page":3,"surahs":[2],"first_ayah":"2:6","last_ayah":"2:16"}
            ]
        }"#;
        let surahs = br#"{
            "surahs":[
                {"number":1,"pages":[1,1]},
                {"number":2,"pages":[2,49]}
            ]
        }"#;
        let divisions = br#"{
            "juz":[
                {"juz":1,"page":1},
                {"juz":2,"page":22}
            ]
        }"#;
        let mut index = MushafIndex::default();
        assert!(index.apply_surahs(surahs));
        assert!(index.apply_divisions(divisions));
        assert!(index.apply_pages(pages));
        assert_eq!(index.surah_start_page(2), 2);
        assert_eq!(index.juz_start_page(2), 22);
        assert_eq!(index.surah_for_page(3), 2);
        assert_eq!(index.juz_for_page(21), 1);
        assert_eq!(index.juz_for_page(22), 2);
        assert_eq!(index.juz_for_page(600), 30);
        assert_eq!(index.page_for_ayah(1, 7), Some(1));
        assert_eq!(index.page_for_ayah(2, 16), Some(3));
        assert_eq!(index.page_for_ayah(2, 17), None);
    }

    #[test]
    fn rejects_malformed_input() {
        assert!(PageWords::parse(b"not json").is_none());
        assert!(parse_pages_index(b"{\"pages\":[{\"page\":1}]}").is_none());
        let mut index = MushafIndex::default();
        assert!(!index.apply_surahs(b"{}"));
        assert!(!index.apply_pages(b"{}"));
    }

    #[test]
    fn maps_riwayah_names_to_mushaf_edition() {
        assert_eq!(MushafEdition::from_riwayah(None), MushafEdition::Hafs);
        assert_eq!(
            MushafEdition::from_riwayah(Some("حفص عن عاصم")),
            MushafEdition::Hafs
        );
        assert_eq!(
            MushafEdition::from_riwayah(Some("ورش عن نافع")),
            MushafEdition::Warsh
        );
        assert_eq!(
            MushafEdition::from_riwayah(Some("warsh_ibrahim_aldosary_128kbps")),
            MushafEdition::Warsh
        );
        assert_eq!(
            MushafEdition::from_riwayah(Some("قالون عن نافع")),
            MushafEdition::Qalon
        );
        assert_eq!(
            MushafEdition::from_riwayah(Some("شعبة عن عاصم")),
            MushafEdition::Shubah
        );
        assert_eq!(
            MushafEdition::from_riwayah(Some("الدوري عن أبي عمرو")),
            MushafEdition::Douri
        );
        // Exact diacritic-bearing strings as returned by mp3quran.net v4 API:
        assert_eq!(
            MushafEdition::from_riwayah(Some("وَرْش عَن نَافِع")),
            MushafEdition::Warsh
        );
        assert_eq!(
            MushafEdition::from_riwayah(Some("قَالُون عَن نَافِع")),
            MushafEdition::Qalon
        );
        assert_eq!(
            MushafEdition::from_riwayah(Some("شُعْبَة عَن عَاصِم")),
            MushafEdition::Shubah
        );
        assert_eq!(
            MushafEdition::from_riwayah(Some("الدُّورِي عَن أَبِي عَمْرو")),
            MushafEdition::Douri
        );
        assert_eq!(
            MushafEdition::from_riwayah(Some("الدُّورِي عَن الكِسَائِي")),
            MushafEdition::Hafs
        );
        assert_eq!(
            MushafEdition::Warsh.svg_url(1),
            "https://raw.githubusercontent.com/quran-ws/quran-svg/main/mushafs/warsh/kfqc/svg/001.svg"
        );
    }
}
