//! Quran ayah & full-page Mushaf artwork rendered from online SVG sources.
//!
//! Full 604-page Mushaf SVGs and per-page word indexes come from the pinned
//! `quran-ws/quran-svg-elements` v2.0.1 release, read locally from the bundled
//! `mushaf` directory (installed next to the exe, or `assets/mushaf` in dev),
//! then the on-disk cache and the release's `cdn.quran.ws` mirror if missing.
//! Pages are rasterized with `resvg` into tintable white-ink egui textures so
//! any reading theme (Dark, Sepia, Pure Black, High Contrast) can tint them.
//!
//! Heavy work (network, XML filtering, SVG rasterization) runs on a dedicated
//! worker thread; the UI thread only uploads finished `ColorImage`s and paints.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use eframe::egui::{Color32, ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;

use crate::api::USER_AGENT;
use crate::mushaf_data::{
    LocalRoots, MushafIndex, PageRange, PageWords, ayah_key, parse_ayah_key, parse_pages_index,
};
pub use crate::mushaf_data::{MushafEdition, PageAyahHitbox};

/// Pinned dataset release (`quran-ws/quran-svg-elements`).
pub const REPO_VERSION: &str = "v2.0.1";
const BASE_URL: &str = "https://cdn.quran.ws/svg/elements/v2.0.1/words";
const PAGE_SVG_WIDTH: u32 = 345;
const PAGE_SVG_HEIGHT: u32 = 550;
/// Total pages in the standard 604-page Madani Mushaf.
pub const TOTAL_MUSHAF_PAGES: u16 = 604;
/// Padding around the cropped ayah, in page (viewBox) units.
const CROP_PADDING: f32 = 4.5;
/// Width in physical pixels used when rasterizing an ayah.
pub const RASTER_WIDTH: u32 = 1080;
/// Width in physical pixels used when rasterizing a full Mushaf page (fast + crisp).
pub const PAGE_RASTER_WIDTH: u32 = 720;
const TEXTURE_CACHE_CAP: usize = 10;
const PAGE_TEXTURE_CACHE_CAP: usize = 6;

/// Standard Madani Mushaf (604-page) starting page for each surah (1..=114).
const SURAH_START_PAGES: [u16; 114] = [
    1, 2, 50, 77, 106, 128, 151, 177, 187, 208, 221, 235, 249, 255, 262, 267, 282, 293, 305, 312,
    322, 332, 342, 350, 359, 367, 377, 385, 396, 404, 411, 415, 418, 428, 434, 440, 446, 453, 458,
    467, 477, 483, 489, 496, 499, 502, 507, 511, 515, 518, 520, 523, 526, 528, 531, 534, 537, 542,
    545, 549, 551, 553, 554, 556, 558, 560, 562, 564, 566, 568, 570, 572, 574, 575, 577, 578, 580,
    582, 583, 585, 586, 587, 587, 589, 590, 591, 591, 592, 593, 594, 595, 595, 596, 596, 597, 597,
    598, 598, 599, 599, 600, 600, 601, 601, 601, 602, 602, 602, 603, 603, 603, 604, 604, 604,
];

/// Standard Madani Mushaf (604-page) starting page for each Juz (1..=30).
const JUZ_START_PAGES: [u16; 30] = [
    1, 22, 42, 62, 82, 102, 121, 142, 162, 182, 201, 222, 242, 262, 282, 302, 322, 342, 362, 382,
    402, 422, 442, 462, 482, 502, 522, 542, 562, 582,
];

/// Starting page (1..=604) of a surah (1..=114).
pub fn surah_start_page(surah: u8) -> u16 {
    if (1..=114).contains(&surah) {
        SURAH_START_PAGES[(surah - 1) as usize]
    } else {
        1
    }
}

/// Starting page (1..=604) of a Juz (1..=30).
pub fn juz_start_page(juz: u8) -> u16 {
    let idx = (juz.clamp(1, 30) - 1) as usize;
    JUZ_START_PAGES[idx]
}

/// Approximate Juz number (1..=30) containing a given Mushaf page (1..=604).
#[allow(dead_code)]
pub fn juz_for_page(page: u16) -> u8 {
    let p = page.clamp(1, TOTAL_MUSHAF_PAGES);
    let mut juz = 1u8;
    for (i, &start) in JUZ_START_PAGES.iter().enumerate() {
        if p >= start {
            juz = (i + 1) as u8;
        } else {
            break;
        }
    }
    juz
}

/// Primary surah (1..=114) displayed on a given Mushaf page (1..=604).
#[allow(dead_code)]
pub fn surah_for_page(page: u16) -> u8 {
    let p = page.clamp(1, TOTAL_MUSHAF_PAGES);
    let mut s = 1u8;
    for (i, &start) in SURAH_START_PAGES.iter().enumerate() {
        if p >= start {
            s = (i + 1) as u8;
        } else {
            break;
        }
    }
    s
}

fn split_key(key: u32) -> (u8, u16) {
    ((key / 1000) as u8, (key % 1000) as u16)
}

// ---------------------------------------------------------------------------
// Worker messages
// ---------------------------------------------------------------------------

enum Task {
    #[allow(dead_code)]
    Ayah { key: u32, offline: bool },
    Page {
        edition: MushafEdition,
        page: u16,
        offline: bool,
    },
}

enum Event {
    Art {
        key: u32,
        aspect: f32,
    },
    Raster {
        key: u32,
        image: ColorImage,
    },
    Failed {
        key: u32,
    },
    PageRaster {
        edition: MushafEdition,
        page: u16,
        image: ColorImage,
        hitboxes: Vec<PageAyahHitbox>,
        words: Option<PageWords>,
    },
    PageHitboxes {
        edition: MushafEdition,
        page: u16,
        hitboxes: Vec<PageAyahHitbox>,
    },
    PageFailed {
        edition: MushafEdition,
        page: u16,
        reason: String,
    },
    AyahPage {
        key: u32,
        page: u16,
    },
}

struct AyahArt {
    svg: String,
    bbox: (f32, f32, f32, f32),
    aspect: f32,
}

// ---------------------------------------------------------------------------
// UI-side store
// ---------------------------------------------------------------------------

struct TextureEntry {
    handle: TextureHandle,
}

/// Holds cached ayah & full-page Mushaf textures plus the background SVG worker.
pub struct QuranSvg {
    tx: Option<Sender<Task>>,
    rx: Receiver<Event>,
    ctx: Context,
    offline: bool,
    requested: HashSet<u32>,
    failed: HashSet<u32>,
    aspects: HashMap<u32, f32>,
    textures: HashMap<u32, TextureEntry>,
    lru: VecDeque<u32>,
    // Full-page Mushaf SVG cache (pages 1..=604)
    edition: MushafEdition,
    page_requested: HashSet<u16>,
    page_failed: HashSet<u16>,
    page_errors: HashMap<u16, String>,
    page_textures: HashMap<u16, TextureEntry>,
    page_hitboxes: HashMap<u16, Vec<PageAyahHitbox>>,
    page_words: HashMap<u16, PageWords>,
    page_lru: VecDeque<u16>,
    ayah_pages: HashMap<u32, u16>,
    /// Offline index tables from the bundled repository files.
    index: MushafIndex,
}

impl QuranSvg {
    pub fn new(ctx: &Context, handle: tokio::runtime::Handle, offline: bool) -> Self {
        let (task_tx, task_rx) = channel::<Task>();
        let (event_tx, event_rx) = channel::<Event>();
        let worker_ctx = ctx.clone();
        let roots = LocalRoots::locate();
        let index = MushafIndex::load(&roots);
        let worker_roots = roots.clone();
        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(8))
            .timeout(std::time::Duration::from_secs(60))
            .tcp_nodelay(true)
            .pool_idle_timeout(std::time::Duration::from_secs(60))
            .user_agent(USER_AGENT)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        let _ = thread::Builder::new()
            .name("quran-svg".to_owned())
            .spawn(move || {
                let mut worker = Worker {
                    handle,
                    client,
                    roots: worker_roots,
                    tx: event_tx,
                    ctx: worker_ctx,
                    pages: None,
                    arts: HashMap::new(),
                };
                for task in task_rx {
                    match task {
                        Task::Ayah { key, offline } => worker.request_ayah(key, offline),
                        Task::Page {
                            edition,
                            page,
                            offline,
                        } => worker.request_page(edition, page, offline),
                    }
                }
            });
        Self {
            tx: Some(task_tx),
            rx: event_rx,
            ctx: ctx.clone(),
            offline,
            requested: HashSet::new(),
            failed: HashSet::new(),
            aspects: HashMap::new(),
            textures: HashMap::new(),
            lru: VecDeque::new(),
            page_requested: HashSet::new(),
            edition: MushafEdition::Hafs,
            page_failed: HashSet::new(),
            page_errors: HashMap::new(),
            page_textures: HashMap::new(),
            page_hitboxes: HashMap::new(),
            page_words: HashMap::new(),
            page_lru: VecDeque::new(),
            ayah_pages: HashMap::new(),
            index,
        }
    }

    pub fn edition(&self) -> MushafEdition {
        self.edition
    }

    /// Switch the active Mushaf riwayah edition (e.g. Hafs → Warsh).
    /// Clears in-memory page caches so pages reload cleanly for the new edition.
    pub fn set_edition(&mut self, edition: MushafEdition) {
        if self.edition == edition {
            return;
        }
        self.edition = edition;
        self.clear_page_cache();
    }

    fn clear_page_cache(&mut self) {
        self.page_requested.clear();
        self.page_failed.clear();
        self.page_errors.clear();
        self.page_textures.clear();
        self.page_hitboxes.clear();
        self.page_words.clear();
        self.page_lru.clear();
    }

    pub fn set_offline(&mut self, offline: bool) {
        if self.offline != offline {
            self.offline = offline;
            self.failed.clear();
            self.page_failed.clear();
            self.page_errors.clear();
        }
    }

    /// Standard Mushaf page aspect ratio (width / height).
    pub fn page_aspect(&self) -> f32 {
        PAGE_SVG_WIDTH as f32 / PAGE_SVG_HEIGHT as f32
    }

    pub fn is_page_pending(&self, page: u16) -> bool {
        self.page_requested.contains(&page)
    }

    pub fn has_page_failed(&self, page: u16) -> bool {
        self.page_failed.contains(&page)
    }

    pub fn page_error(&self, page: u16) -> Option<&str> {
        self.page_errors.get(&page).map(String::as_str)
    }

    pub fn retry_page(&mut self, page: u16) {
        let p = page.clamp(1, TOTAL_MUSHAF_PAGES);
        self.page_failed.remove(&p);
        self.page_errors.remove(&p);
        self.page_requested.remove(&p);
        let _ = self.page_texture(p);
    }

    /// Cached Mushaf page number for a given ayah, if known.
    pub fn page_for_ayah(&self, surah: u8, ayah: u16) -> Option<u16> {
        self.ayah_pages
            .get(&ayah_key(surah, ayah))
            .copied()
            .or_else(|| self.index.page_for_ayah(surah, ayah))
    }

    /// Starting page (1..=604) of a surah according to the bundled index.
    pub fn surah_start_page(&self, surah: u8) -> u16 {
        self.index.surah_start_page(surah)
    }

    /// Starting page (1..=604) of a Juz (1..=30) according to the bundled index.
    pub fn juz_start_page(&self, juz: u8) -> u16 {
        self.index.juz_start_page(juz)
    }

    /// Juz (1..=30) containing a page according to the bundled index.
    pub fn juz_for_page(&self, page: u16) -> u8 {
        self.index.juz_for_page(page)
    }

    /// Primary surah (1..=114) on a page according to the bundled index.
    pub fn surah_for_page(&self, page: u16) -> u8 {
        self.index.surah_for_page(page)
    }

    /// Word boxes and text for a loaded page (from `index/by-page/NNN.json`).
    pub fn page_words(&self, page: u16) -> Option<&PageWords> {
        self.page_words.get(&page)
    }

    /// Display (`qpc`) and copy (`rasm_uthmani`) text of an ayah on a loaded page.
    pub fn ayah_text_on_page(&self, page: u16, surah: u8, ayah: u16) -> Option<(String, String)> {
        let words = self.page_words.get(&page)?;
        let display = words.ayah_display_text(surah, ayah)?;
        let copy = words
            .ayah_copy_text(surah, ayah)
            .unwrap_or_else(|| display.clone());
        Some((display, copy))
    }

    /// Request a page plus its immediate neighbors (startup / manual jumps).
    pub fn prefetch_page(&mut self, page: u16) {
        let page = page.clamp(1, TOTAL_MUSHAF_PAGES);
        self.enqueue_page(page);
        if page < TOTAL_MUSHAF_PAGES {
            self.enqueue_page(page + 1);
        }
        if page > 1 {
            self.enqueue_page(page - 1);
        }
    }

    pub fn page_ayah_hitboxes(&self, page: u16) -> &[PageAyahHitbox] {
        self.page_hitboxes
            .get(&page)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn ayah_at_normalized(&self, page: u16, u: f32, v: f32) -> Option<(u8, u16)> {
        let boxes = self.page_hitboxes.get(&page)?;
        // Exact hit first, preferring the smallest-area hitbox if two overlap.
        let mut best: Option<(f32, u8, u16)> = None;
        for hb in boxes {
            let [x0, y0, x1, y1] = hb.rect;
            if u >= x0 && u <= x1 && v >= y0 && v <= y1 {
                let area = (x1 - x0) * (y1 - y0);
                if best.is_none_or(|(best_a, _, _)| area < best_a) {
                    best = Some((area, hb.surah, hb.ayah));
                }
            }
        }
        if let Some((_, s, a)) = best {
            return Some((s, a));
        }
        // Gentle tolerance for clicks right between lines or near ayah marks.
        let pad_x = 0.012;
        let pad_y = 0.008;
        for hb in boxes {
            let [x0, y0, x1, y1] = hb.rect;
            if u >= x0 - pad_x && u <= x1 + pad_x && v >= y0 - pad_y && v <= y1 + pad_y {
                let area = (x1 - x0) * (y1 - y0);
                if best.is_none_or(|(best_a, _, _)| area < best_a) {
                    best = Some((area, hb.surah, hb.ayah));
                }
            }
        }
        best.map(|(_, s, a)| (s, a))
    }

    /// Returns the full-page Mushaf SVG texture if ready, otherwise schedules loading.
    fn enqueue_page(&mut self, page: u16) {
        if !(1..=TOTAL_MUSHAF_PAGES).contains(&page) {
            return;
        }
        if self.page_textures.contains_key(&page)
            || self.page_requested.contains(&page)
            || self.page_failed.contains(&page)
        {
            return;
        }
        self.page_requested.insert(page);
        if let Some(tx) = &self.tx {
            let _ = tx.send(Task::Page {
                edition: self.edition,
                page,
                offline: self.offline,
            });
        }
    }

    pub fn page_texture(&mut self, page: u16) -> Option<TextureId> {
        let page = page.clamp(1, TOTAL_MUSHAF_PAGES);
        if let Some(entry) = self.page_textures.get(&page) {
            let id = entry.handle.id();
            self.touch_page(page);
            // Current page is ready; prefetch immediate neighbors (±1) to balance speed and RAM.
            if page < TOTAL_MUSHAF_PAGES {
                self.enqueue_page(page + 1);
            }
            if page > 1 {
                self.enqueue_page(page - 1);
            }
            return Some(id);
        }
        // Queue the current page first so it renders immediately.
        self.enqueue_page(page);
        if page < TOTAL_MUSHAF_PAGES {
            self.enqueue_page(page + 1);
        }
        None
    }

    /// Aspect ratio (width / height) of a cropped ayah once its art is ready.
    #[allow(dead_code)]
    pub fn aspect(&self, surah: u8, ayah: u16) -> Option<f32> {
        self.aspects.get(&ayah_key(surah, ayah)).copied()
    }

    #[allow(dead_code)]
    pub fn is_pending(&self, surah: u8, ayah: u16) -> bool {
        self.requested.contains(&ayah_key(surah, ayah))
    }

    #[allow(dead_code)]
    pub fn has_failed(&self, surah: u8, ayah: u16) -> bool {
        self.failed.contains(&ayah_key(surah, ayah))
    }

    /// Returns the ayah texture if ready, otherwise schedules a request.
    #[allow(dead_code)]
    pub fn texture(&mut self, surah: u8, ayah: u16) -> Option<TextureId> {
        let key = ayah_key(surah, ayah);
        if let Some(entry) = self.textures.get(&key) {
            let id = entry.handle.id();
            self.touch(key);
            return Some(id);
        }
        if !self.requested.contains(&key) && !self.failed.contains(&key) {
            self.requested.insert(key);
            if let Some(tx) = &self.tx {
                let _ = tx.send(Task::Ayah {
                    key,
                    offline: self.offline,
                });
            }
        }
        None
    }

    fn touch(&mut self, key: u32) {
        if let Some(position) = self.lru.iter().position(|&entry| entry == key) {
            self.lru.remove(position);
        }
        self.lru.push_back(key);
    }

    fn touch_page(&mut self, page: u16) {
        if let Some(position) = self.page_lru.iter().position(|&entry| entry == page) {
            self.page_lru.remove(position);
        }
        self.page_lru.push_back(page);
    }

    /// Drain worker events and upload finished textures. Call once per frame.
    pub fn tick(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Art { key, aspect } => {
                    self.aspects.insert(key, aspect);
                }
                Event::AyahPage { key, page } => {
                    self.ayah_pages.insert(key, page);
                }
                Event::Raster { key, image } => {
                    self.requested.remove(&key);
                    self.failed.remove(&key);
                    let width = image.resolution()[0];
                    let height = image.resolution()[1];
                    if width == 0 || height == 0 {
                        self.failed.insert(key);
                        continue;
                    }
                    let handle = self.ctx.load_texture(
                        format!("ayah-svg-{key}"),
                        image,
                        TextureOptions::LINEAR,
                    );
                    self.textures.insert(key, TextureEntry { handle });
                    self.touch(key);
                    self.trim_textures();
                }
                Event::Failed { key } => {
                    self.requested.remove(&key);
                    self.failed.insert(key);
                }
                Event::PageRaster {
                    edition,
                    page,
                    image,
                    hitboxes,
                    words,
                } => {
                    if edition != self.edition {
                        continue;
                    }
                    self.page_hitboxes.insert(page, hitboxes);
                    if let Some(words) = words {
                        self.page_words.insert(page, words);
                    }
                    self.page_requested.remove(&page);
                    self.page_failed.remove(&page);
                    self.page_errors.remove(&page);
                    let width = image.resolution()[0];
                    let height = image.resolution()[1];
                    if width == 0 || height == 0 {
                        self.page_failed.insert(page);
                        self.page_errors.insert(
                            page,
                            crate::ui::i18n::t("mushaf.error.empty_image").to_owned(),
                        );
                        continue;
                    }
                    let handle = self.ctx.load_texture(
                        format!("mushaf-page-svg-{}-{page}", edition.slug()),
                        image,
                        TextureOptions::LINEAR,
                    );
                    self.page_textures.insert(page, TextureEntry { handle });
                    self.touch_page(page);
                    self.trim_page_textures();
                }
                Event::PageHitboxes {
                    edition,
                    page,
                    hitboxes,
                } => {
                    if edition == self.edition && !hitboxes.is_empty() {
                        self.page_hitboxes.insert(page, hitboxes);
                    }
                }
                Event::PageFailed {
                    edition,
                    page,
                    reason,
                } => {
                    if edition != self.edition {
                        continue;
                    }
                    self.page_requested.remove(&page);
                    self.page_failed.insert(page);
                    self.page_errors.insert(page, reason);
                }
            }
        }
    }

    fn trim_textures(&mut self) {
        while self.textures.len() > TEXTURE_CACHE_CAP {
            let Some(oldest) = self.lru.pop_front() else {
                break;
            };
            self.textures.remove(&oldest);
        }
    }

    fn trim_page_textures(&mut self) {
        while self.page_textures.len() > PAGE_TEXTURE_CACHE_CAP {
            let Some(oldest) = self.page_lru.pop_front() else {
                break;
            };
            self.page_textures.remove(&oldest);
            self.page_hitboxes.remove(&oldest);
            self.page_words.remove(&oldest);
        }
    }
}

impl Drop for QuranSvg {
    fn drop(&mut self) {
        self.tx.take();
    }
}

// ---------------------------------------------------------------------------
// Worker thread
// ---------------------------------------------------------------------------

struct Worker {
    handle: tokio::runtime::Handle,
    client: reqwest::Client,
    roots: LocalRoots,
    tx: Sender<Event>,
    ctx: Context,
    pages: Option<Vec<PageRange>>,
    arts: HashMap<u32, AyahArt>,
}

impl Worker {
    fn fail_page(&self, edition: MushafEdition, page: u16, reason: String) {
        let _ = self.tx.send(Event::PageFailed {
            edition,
            page,
            reason,
        });
        self.ctx.request_repaint();
    }

    /// Read a repository-relative resource from local storage (bundle first,
    /// then cache), downloading and caching it only when missing and online.
    fn read_resource(&self, rel: &str, offline: bool) -> Option<Vec<u8>> {
        if let Some(bytes) = self.roots.read(rel) {
            return Some(bytes);
        }
        if offline {
            return None;
        }
        let url = format!("{BASE_URL}/{rel}");
        match self.fetch(&url) {
            Ok(bytes) if !bytes.is_empty() => {
                write_atomic(&self.roots.cache_path(rel), &bytes);
                Some(bytes)
            }
            Ok(_) => None,
            Err(error) => {
                log::debug!("mushaf resource {rel} unavailable from {url}: {error}");
                None
            }
        }
    }

    fn request_riwayah_page(&mut self, edition: MushafEdition, page: u16, offline: bool) {
        let page_dir = crate::cache::cache_dir()
            .join("svg")
            .join("riwayat")
            .join(edition.slug());
        let svg_path = page_dir.join(format!("{page:03}.svg"));
        let json_path = page_dir.join(format!("{page:03}.json"));

        let svg_bytes = match fs::read(&svg_path) {
            Ok(cached) if !cached.is_empty() => cached,
            _ if offline => {
                self.fail_page(
                    edition,
                    page,
                    crate::ui::i18n::t_args(
                        "mushaf.error.offline_page",
                        &[("edition", edition.arabic_name())],
                    ),
                );
                return;
            }
            _ => {
                let url = edition.svg_url(page);
                match self.fetch(&url) {
                    Ok(b) if !b.is_empty() => {
                        write_atomic(&svg_path, &b);
                        b
                    }
                    Ok(_) => {
                        self.fail_page(
                            edition,
                            page,
                            crate::ui::i18n::t_args(
                                "mushaf.error.page_empty_response",
                                &[("edition", edition.arabic_name())],
                            ),
                        );
                        return;
                    }
                    Err(e) => {
                        log::debug!(
                            "riwayah page {}/{page} failed from {url}: {e}",
                            edition.slug()
                        );
                        self.fail_page(
                            edition,
                            page,
                            crate::ui::i18n::t_args(
                                "mushaf.error.page_download",
                                &[
                                    ("edition", edition.arabic_name()),
                                    ("error", &e.to_string()),
                                ],
                            ),
                        );
                        return;
                    }
                }
            }
        };

        let Ok(svg) = std::str::from_utf8(&svg_bytes) else {
            self.fail_page(
                edition,
                page,
                crate::ui::i18n::t("mushaf.error.invalid_svg").to_owned(),
            );
            return;
        };

        // Load or fetch ayah polygon JSON for interactive click/gold-glyph mapping.
        let json_bytes = match fs::read(&json_path) {
            Ok(cached) if !cached.is_empty() => Some(cached),
            _ if !offline => {
                let jurl = edition.json_url(page);
                match self.fetch(&jurl) {
                    Ok(b) if !b.is_empty() => {
                        write_atomic(&json_path, &b);
                        Some(b)
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        let hitboxes = json_bytes
            .as_deref()
            .map(|b| parse_riwayah_polygon_hitboxes(svg, b))
            .unwrap_or_default();

        let white_ink = normalize_svg_ink_to_white(svg);
        match rasterize_full_page(&white_ink) {
            Some(image) => {
                let _ = self.tx.send(Event::PageRaster {
                    edition,
                    page,
                    image,
                    hitboxes,
                    words: None,
                });
                self.ctx.request_repaint();
            }
            None => {
                self.fail_page(
                    edition,
                    page,
                    crate::ui::i18n::t("mushaf.error.render_svg").to_owned(),
                );
            }
        }
    }

    fn request_page(&mut self, edition: MushafEdition, page: u16, offline: bool) {
        let page = page.clamp(1, TOTAL_MUSHAF_PAGES);
        if !edition.is_hafs() {
            self.request_riwayah_page(edition, page, offline);
            return;
        }
        // v2.0.1 page SVGs are bundled locally (annotated with `data-ayah-key`)
        // and mirrored at `BASE_URL`; no other page source is used for Hafs.
        let rel = format!("pages/{page:03}.svg");
        let cache_path = self.roots.cache_path(&rel);
        let hitbox_cache_path = self
            .roots
            .cache
            .join("pages")
            .join(format!("{page:03}.hitboxes.json"));

        let bytes = match self.roots.read(&rel) {
            Some(cached) => cached,
            None if offline => {
                self.fail_page(
                    edition,
                    page,
                    crate::ui::i18n::t("mushaf.error.offline_page_generic").to_owned(),
                );
                return;
            }
            None => {
                let url = format!("{BASE_URL}/{rel}");
                match self.fetch(&url) {
                    Ok(b) if !b.is_empty() => {
                        write_atomic(&cache_path, &b);
                        b
                    }
                    Ok(_) => {
                        self.fail_page(
                            edition,
                            page,
                            crate::ui::i18n::t("mushaf.error.page_empty_source").to_owned(),
                        );
                        return;
                    }
                    Err(e) => {
                        log::debug!("mushaf page {page} failed from {url}: {e}");
                        self.fail_page(
                            edition,
                            page,
                            crate::ui::i18n::t_args(
                                "mushaf.error.page_download_plain",
                                &[("error", &e.to_string())],
                            ),
                        );
                        return;
                    }
                }
            }
        };
        let Ok(svg) = std::str::from_utf8(&bytes) else {
            self.fail_page(
                edition,
                page,
                crate::ui::i18n::t("mushaf.error.invalid_svg").to_owned(),
            );
            return;
        };

        // Word boxes/text from the bundled by-page index: drives both ayah
        // hitboxes and per-word hover/panel text, without scanning SVG XML.
        let json_rel = format!("index/by-page/{page:03}.json");
        let words = self
            .read_resource(&json_rel, offline)
            .and_then(|bytes| PageWords::parse(&bytes));
        let cached_hitboxes = if words.is_none() {
            load_cached_hitboxes(&hitbox_cache_path)
        } else {
            None
        };
        let need_extract =
            words.is_none() && cached_hitboxes.is_none() && svg.contains("data-ayah-key");
        let hitboxes = match &words {
            Some(parsed) => parsed.hitboxes.clone(),
            None => cached_hitboxes.unwrap_or_default(),
        };

        // Normalize dark ink to white without redundant full-SVG allocations.
        let white_ink = normalize_svg_ink_to_white(svg);
        match rasterize_full_page(&white_ink) {
            Some(image) => {
                // Deliver the raster immediately so the page renders with its words/hitboxes.
                let _ = self.tx.send(Event::PageRaster {
                    edition,
                    page,
                    image,
                    hitboxes,
                    words,
                });
                self.ctx.request_repaint();
                if need_extract {
                    let extracted = extract_page_hitboxes(svg);
                    if !extracted.is_empty() {
                        save_cached_hitboxes(&hitbox_cache_path, &extracted);
                        let _ = self.tx.send(Event::PageHitboxes {
                            edition,
                            page,
                            hitboxes: extracted,
                        });
                        self.ctx.request_repaint();
                    }
                }
            }
            None => {
                self.fail_page(
                    edition,
                    page,
                    crate::ui::i18n::t("mushaf.error.render_svg").to_owned(),
                );
            }
        }
    }

    fn request_ayah(&mut self, key: u32, offline: bool) {
        if !self.arts.contains_key(&key)
            && let Err(error) = self.ensure_page_arts(key, offline)
        {
            log::debug!("ayah SVG {:?} unavailable: {error}", split_key(key));
            let _ = self.tx.send(Event::Failed { key });
            self.ctx.request_repaint();
            return;
        }
        let Some(art) = self.arts.get(&key) else {
            let _ = self.tx.send(Event::Failed { key });
            self.ctx.request_repaint();
            return;
        };
        match rasterize(art) {
            Some(image) => {
                let _ = self.tx.send(Event::Raster { key, image });
            }
            None => {
                let _ = self.tx.send(Event::Failed { key });
            }
        }
        self.ctx.request_repaint();
    }

    fn ensure_page_arts(&mut self, key: u32, offline: bool) -> Result<(), String> {
        let (surah, ayah) = split_key(key);
        let page = {
            let pages = self.ensure_index(offline)?;
            find_page(pages, surah, ayah)
                .ok_or_else(|| "ayah not found in page index".to_owned())?
        };
        let _ = self.tx.send(Event::AyahPage { key, page });
        let rel = format!("pages/{page:03}.svg");
        let bytes = match self.roots.read(&rel) {
            Some(bytes) => bytes,
            None => {
                if offline {
                    return Err("offline and page is not cached".to_owned());
                }
                let url = format!("{BASE_URL}/{rel}");
                let bytes = self.fetch(&url)?;
                write_atomic(&self.roots.cache_path(&rel), &bytes);
                bytes
            }
        };
        let svg = std::str::from_utf8(&bytes).map_err(|error| error.to_string())?;
        let white_ink = svg.replace("#231f20", "#ffffff");
        let arts = build_page_arts(&white_ink);
        if arts.is_empty() {
            return Err("no ayahs extracted from page".to_owned());
        }
        for (art_key, art) in arts {
            let _ = self.tx.send(Event::AyahPage { key: art_key, page });
            if !self.arts.contains_key(&art_key) {
                let _ = self.tx.send(Event::Art {
                    key: art_key,
                    aspect: art.aspect,
                });
                if self.arts.len() >= 48 {
                    self.arts.clear();
                }
                self.arts.insert(art_key, art);
            }
        }
        if self.arts.contains_key(&key) {
            Ok(())
        } else {
            Err("ayah missing from its page".to_owned())
        }
    }

    fn ensure_index(&mut self, offline: bool) -> Result<&[PageRange], String> {
        if self.pages.is_none() {
            let bytes = match self.roots.read("index/pages.json") {
                Some(bytes) => bytes,
                None => {
                    if offline {
                        return Err("offline and page index is not cached".to_owned());
                    }
                    let url = format!("{BASE_URL}/index/pages.json");
                    let bytes = self.fetch(&url)?;
                    write_atomic(&self.roots.cache_path("index/pages.json"), &bytes);
                    bytes
                }
            };
            let pages = parse_pages_index(&bytes)
                .ok_or_else(|| "page index was invalid or empty".to_owned())?;
            self.pages = Some(pages);
        }
        Ok(self.pages.as_deref().unwrap_or(&[]))
    }

    fn fetch(&self, url: &str) -> Result<Vec<u8>, String> {
        self.handle.block_on(async {
            let response = self
                .client
                .get(url)
                .send()
                .await
                .map_err(|error| error.to_string())?;
            let status = response.status();
            if !status.is_success() {
                return Err(format!("HTTP {status}"));
            }
            let bytes = response.bytes().await.map_err(|error| error.to_string())?;
            Ok(bytes.to_vec())
        })
    }
}

fn find_page(pages: &[PageRange], surah: u8, ayah: u16) -> Option<u16> {
    let target = (surah, ayah);
    pages
        .iter()
        .find(|page| page.surahs.contains(&surah) && page.first <= target && target <= page.last)
        .map(|page| page.page)
}

fn normalize_svg_ink_to_white(svg: &str) -> String {
    let mut out = if svg.contains("#231f20") {
        svg.replace("#231f20", "#ffffff")
    } else {
        svg.to_owned()
    };
    if out.contains("#231F20") {
        out = out.replace("#231F20", "#ffffff");
    }
    if out.contains("#000000") {
        out = out.replace("#000000", "#ffffff");
    }
    if out.contains("fill=\"black\"") {
        out = out.replace("fill=\"black\"", "fill=\"#ffffff\"");
    }
    out
}

#[derive(serde::Deserialize)]
struct RawRiwayahPolygon {
    #[serde(rename = "surahNumber")]
    surah_number: u8,
    #[serde(rename = "ayahNumber")]
    ayah_number: u16,
    polygon: String,
}

/// Parse `quran-ws/quran-svg` polygon JSON into normalized `PageAyahHitbox` items.
///
/// Handles both formats used by `quran-ws/quran-svg`:
/// * SVG path `d` format with one or more `M x y L x y ... Z` subpaths (pages 3..604).
///   Each subpath becomes its own tight `PageAyahHitbox` so shared lines stay accurate.
/// * Comma-separated `x,y` point lists (used on opening pages like `001.json`).
fn parse_riwayah_polygon_hitboxes(svg: &str, json_bytes: &[u8]) -> Vec<PageAyahHitbox> {
    let items: Vec<RawRiwayahPolygon> = match serde_json::from_slice(json_bytes) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let (vb_x, vb_y, vb_w, vb_h) = roxmltree::Document::parse(svg)
        .ok()
        .and_then(|doc| {
            let root = doc.root_element();
            let parts: Vec<f32> = root
                .attribute("viewBox")?
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|s| !s.is_empty())
                .filter_map(|s| s.parse::<f32>().ok())
                .collect();
            if parts.len() == 4 && parts[2] > 0.0 && parts[3] > 0.0 {
                Some((parts[0], parts[1], parts[2], parts[3]))
            } else {
                None
            }
        })
        .unwrap_or((0.0, 0.0, PAGE_SVG_WIDTH as f32, PAGE_SVG_HEIGHT as f32));

    let push_bbox = |out: &mut Vec<PageAyahHitbox>,
                     surah: u8,
                     ayah: u16,
                     min_x: f32,
                     min_y: f32,
                     max_x: f32,
                     max_y: f32| {
        if !min_x.is_finite() || max_x <= min_x || max_y <= min_y {
            return;
        }
        let u0 = ((min_x - vb_x) / vb_w).clamp(0.0, 1.0);
        let v0 = ((min_y - vb_y) / vb_h).clamp(0.0, 1.0);
        let u1 = ((max_x - vb_x) / vb_w).clamp(0.0, 1.0);
        let v1 = ((max_y - vb_y) / vb_h).clamp(0.0, 1.0);
        if u1 > u0 && v1 > v0 {
            out.push(PageAyahHitbox {
                surah,
                ayah,
                rect: [u0, v0, u1, v1],
            });
        }
    };

    let mut out = Vec::with_capacity(items.len() * 2);
    for item in items {
        let poly = item.polygon.trim();
        if poly.contains(['M', 'm', 'L', 'l']) {
            // SVG path `d` string: split into separate subpaths on `M`/`m`.
            for sub in poly.split(['M', 'm']) {
                let nums: Vec<f32> = sub
                    .split(|c: char| {
                        c.is_whitespace()
                            || c == ','
                            || c == 'L'
                            || c == 'l'
                            || c == 'Z'
                            || c == 'z'
                    })
                    .filter(|s| !s.is_empty())
                    .filter_map(|s| s.parse::<f32>().ok())
                    .collect();
                if nums.len() < 4 {
                    continue;
                }
                let mut min_x = f32::INFINITY;
                let mut min_y = f32::INFINITY;
                let mut max_x = f32::NEG_INFINITY;
                let mut max_y = f32::NEG_INFINITY;
                for pair in nums.chunks_exact(2) {
                    let (x, y) = (pair[0], pair[1]);
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
                push_bbox(
                    &mut out,
                    item.surah_number,
                    item.ayah_number,
                    min_x,
                    min_y,
                    max_x,
                    max_y,
                );
            }
        } else {
            // Comma-separated `x,y` point list.
            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for pair in poly.split_whitespace() {
                let Some((xs, ys)) = pair.split_once(',') else {
                    continue;
                };
                let (Ok(x), Ok(y)) = (xs.parse::<f32>(), ys.parse::<f32>()) else {
                    continue;
                };
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
            push_bbox(
                &mut out,
                item.surah_number,
                item.ayah_number,
                min_x,
                min_y,
                max_x,
                max_y,
            );
        }
    }
    out
}

fn load_cached_hitboxes(path: &std::path::Path) -> Option<Vec<PageAyahHitbox>> {
    let bytes = fs::read(path).ok()?;
    let parsed: Vec<PageAyahHitbox> = serde_json::from_slice(&bytes).ok()?;
    if parsed.is_empty() {
        None
    } else {
        Some(parsed)
    }
}

fn save_cached_hitboxes(path: &std::path::Path, hitboxes: &[PageAyahHitbox]) {
    if hitboxes.is_empty() {
        return;
    }
    if let Ok(bytes) = serde_json::to_vec(hitboxes) {
        write_atomic(path, &bytes);
    }
}

fn write_atomic(path: &std::path::Path, bytes: &[u8]) {
    let Some(parent) = path.parent() else {
        return;
    };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    let tmp = path.with_extension("part");
    if fs::write(&tmp, bytes).is_ok() {
        let _ = fs::rename(&tmp, path);
    }
}

// ---------------------------------------------------------------------------
// SVG extraction + rasterization
// ---------------------------------------------------------------------------

/// Locate a single-ayah vector slide for any supported Mushaf edition.
///
/// For `MushafEdition::Hafs`, checks bundled `ayah_slides/{surah:03}/{ayah:03}.svg`.
/// For non-Hafs editions (`Warsh`, `Qalon`, `Shubah`, `Douri`), checks segmented slides
/// generated by `tools/segment_riwayah_svgs.py` under:
/// 1. `%APPDATA%\QuranStream\cache\svg\riwayat_slides\{slug}\{surah:03}\{ayah:03}.svg`
/// 2. Bundled `mushaf/riwayat_slides/{slug}/{surah:03}/{ayah:03}.svg`
pub fn ayah_slide_path_for_edition(
    edition: MushafEdition,
    surah: u8,
    ayah: u16,
) -> Option<PathBuf> {
    if !edition.is_hafs() {
        let rel = PathBuf::from("riwayat_slides")
            .join(edition.slug())
            .join(format!("{surah:03}"))
            .join(format!("{ayah:03}.svg"));
        let cached = crate::cache::cache_dir().join("svg").join(&rel);
        if cached.is_file() {
            return Some(cached);
        }
        let mut candidates = Vec::new();
        if let Some(dir) = crate::mushaf_data::bundled_dir() {
            candidates.push(dir);
        }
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
        return candidates
            .into_iter()
            .map(|root| root.join(&rel))
            .find(|p| p.is_file());
    }
    ayah_slide_path(surah, ayah)
}

/// Locate a bundled single-ayah vector slide (`ayah_slides/{surah:03}/{ayah:03}.svg`).
pub fn ayah_slide_path(surah: u8, ayah: u16) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = crate::mushaf_data::bundled_dir() {
        candidates.push(dir);
    }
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
    candidates
        .into_iter()
        .map(|root| {
            root.join("ayah_slides")
                .join(format!("{surah:03}"))
                .join(format!("{ayah:03}.svg"))
        })
        .find(|p| p.is_file())
}

/// Rasterize a single-ayah slide SVG for a given edition into an RGBA `ColorImage`.
pub fn rasterize_ayah_slide_for_edition(
    edition: MushafEdition,
    surah: u8,
    ayah: u16,
    target_width: u32,
) -> Option<ColorImage> {
    let path = ayah_slide_path_for_edition(edition, surah, ayah)?;
    let svg = std::fs::read_to_string(path).ok()?;
    let options = usvg::Options::default();
    let tree = usvg::Tree::from_str(&svg, &options).ok()?;
    let size = tree.size();
    let w_units = size.width().max(1.0);
    let h_units = size.height().max(1.0);
    let target_w = target_width.clamp(320, 1400);
    let scale = target_w as f32 / w_units;
    let pixel_width = target_w;
    let pixel_height = ((h_units * scale).ceil() as u32).clamp(1, 1200);
    let mut pixmap = Pixmap::new(pixel_width, pixel_height)?;
    let transform = Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    // Convert rendered SVG into a premultiplied white alpha mask so egui's
    // image tint (`theme.text`) paints the ayah crisply in both dark and light themes.
    let mut data = pixmap.take();
    for px in data.chunks_exact_mut(4) {
        let a = px[3];
        px[0] = a;
        px[1] = a;
        px[2] = a;
    }
    Some(ColorImage::from_rgba_premultiplied(
        [pixel_width as usize, pixel_height as usize],
        &data,
    ))
}

/// Rasterize a single-ayah slide SVG into an RGBA `ColorImage`.
pub fn rasterize_ayah_slide(surah: u8, ayah: u16, target_width: u32) -> Option<ColorImage> {
    let path = ayah_slide_path(surah, ayah)?;
    let svg = std::fs::read_to_string(path).ok()?;
    let options = usvg::Options::default();
    let tree = usvg::Tree::from_str(&svg, &options).ok()?;
    let size = tree.size();
    let w_units = size.width().max(1.0);
    let h_units = size.height().max(1.0);
    let target_w = target_width.clamp(320, 1400);
    let scale = target_w as f32 / w_units;
    let pixel_width = target_w;
    let pixel_height = ((h_units * scale).ceil() as u32).clamp(1, 1200);
    let mut pixmap = Pixmap::new(pixel_width, pixel_height)?;
    let transform = Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    // Convert rendered SVG into a premultiplied white alpha mask so egui's
    // image tint (`theme.text`) paints the ayah crisply in both dark and light themes.
    let mut data = pixmap.take();
    for px in data.chunks_exact_mut(4) {
        let a = px[3];
        px[0] = a;
        px[1] = a;
        px[2] = a;
    }
    Some(ColorImage::from_rgba_premultiplied(
        [pixel_width as usize, pixel_height as usize],
        &data,
    ))
}

/// Normalize an Arabic word for resilient matching between Uthmani SVG
/// `data-rasm-uthmani` attributes and السراج في بيان غريب القرآن terms.
pub fn normalize_arabic_word(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            // Skip harakat, shaddah, sukun, dagger alif, tatweel, and Quranic stop marks.
            '\u{064B}'..='\u{065F}'
            | '\u{0670}'
            | '\u{06D6}'..='\u{06ED}'
            | '\u{0640}'
            | '\u{FEFF}' => {}
            'أ' | 'إ' | 'آ' | 'ٱ' => out.push('ا'),
            'ة' => out.push('ه'),
            'ى' => out.push('ي'),
            'ؤ' => out.push('و'),
            'ئ' => out.push('ي'),
            '\u{0621}'..='\u{064A}' => out.push(ch),
            _ => {}
        }
    }
    out
}

/// Parse concise `term: simple meaning` entries from السراج في بيان غريب القرآن
/// (or الميسّر في الغريب), strictly rejecting long tafsir paragraphs.
pub fn parse_gharib_entries(word_meanings: &str) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    for raw_line in word_meanings
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
    {
        // Skip numbered tafsir commentary lines like `(31) يذكر تعالى...`.
        if raw_line.starts_with('(') {
            continue;
        }
        let Some((raw_term, raw_meaning)) = raw_line.split_once(':') else {
            continue;
        };
        let term = raw_term
            .trim()
            .trim_matches(|c: char| {
                matches!(
                    c,
                    '«' | '»' | '"' | '﴿' | '﴾' | '{' | '}' | '[' | ']' | '•' | '-'
                )
            })
            .trim();
        let meaning = raw_meaning.trim().trim_end_matches('.').trim();
        let term_words = term.split_whitespace().count();
        if term.is_empty()
            || meaning.is_empty()
            || term_words == 0
            || term_words > 4
            || term.chars().count() > 40
            || meaning.chars().count() > 160
        {
            continue;
        }
        entries.push((term.to_owned(), meaning.to_owned()));
    }
    entries
}

fn collect_normalized_terms(terms: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for term in terms {
        for part in term.split(|c: char| c.is_whitespace() || c == '،' || c == '-' || c == 'ـ') {
            let norm = normalize_arabic_word(part);
            if norm.chars().count() >= 2 && !out.contains(&norm) {
                out.push(norm);
            }
        }
    }
    out
}

/// Strip internal alifs (after the first letter) so Uthmani dagger-alif
/// spellings like `ضَلَـٰلٍ` (normalizes to `ضلل`) match standard spellings
/// like `ضَلَالٍ` (normalizes to `ضلال`).
fn strip_internal_alif(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && ch == 'ا' {
            continue;
        }
        out.push(ch);
    }
    out
}

fn word_matches_terms(rasm: Option<&str>, norm_terms: &[String]) -> bool {
    if norm_terms.is_empty() {
        return false;
    }
    let Some(raw) = rasm else {
        return false;
    };
    let nw = normalize_arabic_word(raw);
    if nw.chars().count() < 2 {
        return false;
    }
    let nw_no_alif = strip_internal_alif(&nw);
    for nt in norm_terms {
        if nw == *nt {
            return true;
        }
        let nt_no_alif = strip_internal_alif(nt);
        if nw_no_alif.chars().count() >= 3 && nw_no_alif == nt_no_alif {
            return true;
        }
        if nw.chars().count() >= 4 && nt.chars().count() >= 4 {
            if nw.strip_prefix('و') == Some(nt.as_str())
                || nt.strip_prefix('و') == Some(nw.as_str())
                || nw.strip_prefix('ف') == Some(nt.as_str())
                || nt.strip_prefix('ف') == Some(nw.as_str())
            {
                return true;
            }
        }
        if nw_no_alif.chars().count() >= 3 && nt_no_alif.chars().count() >= 3 {
            if nw_no_alif.strip_prefix('و') == Some(nt_no_alif.as_str())
                || nt_no_alif.strip_prefix('و') == Some(nw_no_alif.as_str())
                || nw_no_alif.strip_prefix('ف') == Some(nt_no_alif.as_str())
                || nt_no_alif.strip_prefix('ف') == Some(nw_no_alif.as_str())
            {
                return true;
            }
        }
    }
    false
}

fn recolor_svg_fills(raw_xml: &str, hex: &str) -> String {
    let rep_d = format!(r#"fill="{hex}""#);
    let rep_s = format!("fill='{hex}'");
    let mut out = raw_xml
        .replace(r##"fill="#231f20""##, &rep_d)
        .replace(r##"fill="#231F20""##, &rep_d)
        .replace(r##"fill='#231f20'"##, &rep_s)
        .replace(r##"fill="#000000""##, &rep_d)
        .replace(r##"fill="#000""##, &rep_d)
        .replace(r##"fill='#000000'"##, &rep_s)
        .replace(r##"fill='#000'"##, &rep_s)
        .replace(r#"fill="black""#, &rep_d)
        .replace(r#"fill='black'"#, &rep_s)
        .replace(r#"fill="currentColor""#, &rep_d)
        .replace(r#"fill="rgb(0,0,0)""#, &rep_d)
        .replace(r#"fill="rgb(0, 0, 0)""#, &rep_d)
        .replace(r#"fill="rgb(35,31,32)""#, &rep_d)
        .replace(r#"fill="rgb(35, 31, 32)""#, &rep_d);
    if out.contains("fill:#231f20")
        || out.contains("fill:#231F20")
        || out.contains("fill:#000")
        || out.contains("fill:black")
    {
        let rep_css = format!("fill:{hex}");
        out = out
            .replace("fill:#231f20", &rep_css)
            .replace("fill:#231F20", &rep_css)
            .replace("fill:#000000", &rep_css)
            .replace("fill:#000", &rep_css)
            .replace("fill:black", &rep_css);
    }
    out
}

struct SlideToken<'a> {
    raw_xml: &'a str,
    rasm: Option<String>,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    ref_y: f32,
    is_mark: bool,
}

impl<'a> SlideToken<'a> {
    fn width(&self) -> f32 {
        (self.right - self.left).max(0.0)
    }
}

struct SlideUnit {
    token_indices: Vec<usize>,
    gap_after_first: f32,
    width: f32,
}

fn parse_matrix_linear(transform: &str) -> Option<(f32, f32, f32, f32)> {
    let start = transform.find("matrix(")?;
    let rest = &transform[start + "matrix(".len()..];
    let end = rest.find(')')?;
    let nums: Vec<f32> = rest[..end]
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<f32>().ok())
        .collect();
    if nums.len() == 6 {
        Some((nums[0], nums[1], nums[2], nums[3]))
    } else {
        None
    }
}

fn node_has_class(node: roxmltree::Node<'_, '_>, target: &str) -> bool {
    node.attribute("class")
        .is_some_and(|c| c.split_whitespace().any(|w| w == target))
}

fn extract_reflow_tokens(svg: &str) -> Option<((f32, f32, f32, f32), Vec<SlideToken<'_>>)> {
    let doc = roxmltree::Document::parse(svg).ok()?;
    let root = doc.root_element();
    // Root wrapper group normally carries matrix(1.3333 0 0 -1.3333 tx ty).
    let wrapper = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "g")?;
    let mat = wrapper
        .attribute("transform")
        .and_then(parse_matrix_linear)
        .unwrap_or((1.3333, 0.0, 0.0, -1.3333));
    let (ma, mb, mc, md) = mat;
    let options = usvg::Options::default();

    let mut tokens: Vec<SlideToken<'_>> = Vec::new();
    for line_node in wrapper.children().filter(|n| n.is_element()) {
        if !node_has_class(line_node, "ayah-line") {
            continue;
        }
        let line_start = tokens.len();
        let mut line_top = f32::INFINITY;
        let mut line_bottom = f32::NEG_INFINITY;
        for child in line_node
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "g")
        {
            let has_word = child.descendants().any(|d| node_has_class(d, "word"));
            let has_mark = child.descendants().any(|d| node_has_class(d, "ayah-mark"));
            if !has_word && !has_mark {
                continue;
            }
            let raw_xml = &svg[child.range()];
            let probe = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:ayah="https://quranpedia.net" viewBox="0 0 1000 1000"><g transform="matrix({ma} {mb} {mc} {md} 0 0)">{raw_xml}</g></svg>"#
            );
            let Ok(tree) = usvg::Tree::from_str(&probe, &options) else {
                continue;
            };
            let Some(bbox) = tree.root().abs_bounding_box() else {
                continue;
            };
            line_top = line_top.min(bbox.top());
            line_bottom = line_bottom.max(bbox.bottom());
            let rasm = child
                .descendants()
                .find(|d| node_has_class(*d, "word"))
                .and_then(|d| d.attribute("data-rasm-uthmani").map(str::to_owned));
            tokens.push(SlideToken {
                raw_xml,
                rasm,
                left: bbox.left(),
                right: bbox.right(),
                top: bbox.top(),
                bottom: bbox.bottom(),
                ref_y: 0.0,
                is_mark: has_mark && !has_word,
            });
        }
        // Assign every token from this original line the SAME measured bbox midpoint
        // so inter-word vertical offsets stay 100% intact and line height is exact.
        if tokens.len() > line_start && line_top.is_finite() && line_bottom.is_finite() {
            let line_mid = (line_top + line_bottom) * 0.5;
            for t in &mut tokens[line_start..] {
                t.ref_y = line_mid;
            }
        }
    }
    if tokens.is_empty() {
        return None;
    }
    Some((mat, tokens))
}

fn build_slide_units(tokens: &[SlideToken<'_>], mark_gap: f32) -> Vec<SlideUnit> {
    let mut units: Vec<SlideUnit> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        if i + 1 < tokens.len() && !tokens[i].is_mark && tokens[i + 1].is_mark {
            let w = tokens[i].width() + mark_gap + tokens[i + 1].width();
            units.push(SlideUnit {
                token_indices: vec![i, i + 1],
                gap_after_first: mark_gap,
                width: w,
            });
            i += 2;
        } else {
            units.push(SlideUnit {
                token_indices: vec![i],
                gap_after_first: 0.0,
                width: tokens[i].width(),
            });
            i += 1;
        }
    }
    units
}

fn split_units_into_lines(units: &[SlideUnit], word_gap: f32, n_lines: usize) -> Vec<Vec<usize>> {
    let n = units.len();
    if n == 0 || n_lines <= 1 || n <= 1 {
        return vec![(0..n).collect()];
    }
    let total_w: f32 =
        units.iter().map(|u| u.width).sum::<f32>() + word_gap * (n.saturating_sub(1) as f32);
    let target = total_w / (n_lines as f32);
    let mut lines: Vec<Vec<usize>> = Vec::with_capacity(n_lines);
    let mut cur: Vec<usize> = Vec::new();
    let mut cur_w = 0.0;
    for (idx, u) in units.iter().enumerate() {
        let next_w = if cur.is_empty() {
            u.width
        } else {
            cur_w + word_gap + u.width
        };
        let remaining_lines = n_lines.saturating_sub(lines.len() + 1);
        let remaining_items = n - idx;
        if !cur.is_empty() && remaining_lines > 0 {
            let cur_dist = (cur_w - target).abs();
            let next_dist = (next_w - target).abs();
            if (next_w > target && next_dist > cur_dist) || remaining_items == remaining_lines {
                lines.push(cur);
                cur = vec![idx];
                cur_w = u.width;
                continue;
            }
        }
        cur.push(idx);
        cur_w = next_w;
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    // Avoid an orphan single-word last line when the previous line has >= 3 units.
    if lines.len() >= 2 && lines.last().is_some_and(|l| l.len() == 1) {
        let prev_len = lines[lines.len() - 2].len();
        if prev_len >= 3 {
            let last_idx = lines.len() - 1;
            if let Some(moved) = lines[last_idx - 1].pop() {
                lines[last_idx].insert(0, moved);
            }
        }
    }
    lines
}

fn line_metrics(
    line: &[usize],
    units: &[SlideUnit],
    tokens: &[SlideToken<'_>],
    word_gap: f32,
) -> (f32, f32, f32) {
    let mut width = 0.0;
    let mut above = 0.0f32;
    let mut below = 0.0f32;
    for (pos, &uidx) in line.iter().enumerate() {
        let u = &units[uidx];
        if pos > 0 {
            width += word_gap;
        }
        width += u.width;
        for &tidx in &u.token_indices {
            let t = &tokens[tidx];
            above = above.max(t.ref_y - t.top);
            below = below.max(t.bottom - t.ref_y);
        }
    }
    (width, above, below)
}

/// Rasterize a single-ayah SVG slide dynamically reflowed into balanced lines
/// that best fill `(view_w, view_h)` at crisp `px_per_pt` resolution.
pub fn rasterize_ayah_slide_reflow(
    surah: u8,
    ayah: u16,
    view_w: f32,
    view_h: f32,
    px_per_pt: f32,
    text_color: Color32,
    highlight_color: Color32,
    highlight_terms: &[String],
) -> Option<ColorImage> {
    rasterize_ayah_slide_reflow_for_edition(
        MushafEdition::Hafs,
        surah,
        ayah,
        view_w,
        view_h,
        px_per_pt,
        text_color,
        highlight_color,
        highlight_terms,
    )
}

/// Rasterize a non-Hafs segmented ayah slide while preserving EVERY word's exact
/// original Mushaf coordinates (`data-preserve-layout="1"`), centering each line
/// cleanly, and painting matching الغريب (`data-rasm-uthmani`) words in `highlight_color`.
fn rasterize_ayah_slide_preserve_layout(
    svg: &str,
    view_w: f32,
    view_h: f32,
    px_per_pt: f32,
    text_color: Color32,
    highlight_color: Color32,
    highlight_terms: &[String],
) -> Option<ColorImage> {
    let doc = roxmltree::Document::parse(svg).ok()?;
    let root = doc.root_element();
    let wrapper = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "g")?;
    let options = usvg::Options::default();

    let text_hex = format!(
        "#{:02x}{:02x}{:02x}",
        text_color.r(),
        text_color.g(),
        text_color.b()
    );
    let highlight_hex = format!(
        "#{:02x}{:02x}{:02x}",
        highlight_color.r(),
        highlight_color.g(),
        highlight_color.b()
    );
    let norm_terms = collect_normalized_terms(highlight_terms);

    struct LineRender {
        left: f32,
        right: f32,
        top: f32,
        bottom: f32,
        body: String,
    }

    let mut lines: Vec<LineRender> = Vec::new();
    for line_node in wrapper
        .children()
        .filter(|n| n.is_element() && node_has_class(*n, "ayah-line"))
    {
        let mut l_left = f32::INFINITY;
        let mut l_right = f32::NEG_INFINITY;
        let mut l_top = f32::INFINITY;
        let mut l_bottom = f32::NEG_INFINITY;
        let mut l_body = String::new();

        for child in line_node
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "g")
        {
            if !node_has_class(child, "word") && !node_has_class(child, "ayah-mark") {
                continue;
            }
            let raw_xml = &svg[child.range()];
            let probe = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:ayah="https://quranpedia.net" viewBox="0 0 1000 1000">{raw_xml}</svg>"#
            );
            if let Ok(tree) = usvg::Tree::from_str(&probe, &options)
                && let Some(bbox) = tree.root().abs_bounding_box()
            {
                l_left = l_left.min(bbox.left());
                l_right = l_right.max(bbox.right());
                l_top = l_top.min(bbox.top());
                l_bottom = l_bottom.max(bbox.bottom());
            }
            let rasm = child.attribute("data-rasm-uthmani");
            let fill = if node_has_class(child, "word") && word_matches_terms(rasm, &norm_terms) {
                highlight_hex.as_str()
            } else {
                text_hex.as_str()
            };
            l_body.push_str(&format!(r#"<g fill="{fill}">{raw_xml}</g>"#));
        }

        if !l_body.is_empty()
            && l_left.is_finite()
            && l_right.is_finite()
            && l_top.is_finite()
            && l_bottom.is_finite()
        {
            lines.push(LineRender {
                left: l_left,
                right: l_right,
                top: l_top,
                bottom: l_bottom,
                body: l_body,
            });
        }
    }

    if lines.is_empty() {
        return None;
    }

    const LINE_GAP: f32 = 5.0;
    const PAD_X: f32 = 10.0;
    const PAD_Y: f32 = 6.0;

    let max_lw = lines
        .iter()
        .map(|l| (l.right - l.left).max(1.0))
        .fold(1.0f32, f32::max);
    let total_lh: f32 = lines
        .iter()
        .map(|l| (l.bottom - l.top).max(1.0))
        .sum::<f32>()
        + LINE_GAP * (lines.len().saturating_sub(1) as f32);

    let canvas_w = (max_lw + PAD_X * 2.0).max(40.0);
    let canvas_h = (total_lh + PAD_Y * 2.0).max(20.0);

    let mut out_body = String::with_capacity(svg.len() + 1024);
    let mut cursor_y = PAD_Y;
    for l in &lines {
        let lw = (l.right - l.left).max(1.0);
        let lh = (l.bottom - l.top).max(1.0);
        let dx = (canvas_w - lw) * 0.5 - l.left;
        let dy = cursor_y - l.top;
        out_body.push_str(&format!(
            r#"<g transform="translate({dx:.2} {dy:.2})">{}</g>"#,
            l.body
        ));
        cursor_y += lh + LINE_GAP;
    }

    let rendered_svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:ayah="https://quranpedia.net" viewBox="0 0 {canvas_w:.2} {canvas_h:.2}">{out_body}</svg>"#
    );
    let tree = usvg::Tree::from_str(&rendered_svg, &options).ok()?;
    let box_w = view_w.max(180.0);
    let box_h = view_h.max(60.0);
    let fit_scale = (box_w / canvas_w).min(box_h / canvas_h);
    let final_scale = fit_scale * px_per_pt.max(1.0);
    let max_px = 2048.0f32;
    let clamped_scale = final_scale
        .min(max_px / canvas_w)
        .min(max_px / canvas_h)
        .max(0.25);
    let pixel_w = ((canvas_w * clamped_scale).ceil() as u32).clamp(64, 2048);
    let pixel_h = ((canvas_h * clamped_scale).ceil() as u32).clamp(32, 2048);
    let mut pixmap = Pixmap::new(pixel_w, pixel_h)?;
    resvg::render(
        &tree,
        Transform::from_scale(pixel_w as f32 / canvas_w, pixel_h as f32 / canvas_h),
        &mut pixmap.as_mut(),
    );
    let data = pixmap.take();
    Some(ColorImage::from_rgba_premultiplied(
        [pixel_w as usize, pixel_h as usize],
        &data,
    ))
}

/// Edition-aware variant of `rasterize_ayah_slide_reflow`.
pub fn rasterize_ayah_slide_reflow_for_edition(
    edition: MushafEdition,
    surah: u8,
    ayah: u16,
    view_w: f32,
    view_h: f32,
    px_per_pt: f32,
    text_color: Color32,
    highlight_color: Color32,
    highlight_terms: &[String],
) -> Option<ColorImage> {
    let path = ayah_slide_path_for_edition(edition, surah, ayah)?;
    let svg = std::fs::read_to_string(path).ok()?;
    if svg.contains(r#"data-preserve-layout="1""#) {
        return rasterize_ayah_slide_preserve_layout(
            &svg,
            view_w,
            view_h,
            px_per_pt,
            text_color,
            highlight_color,
            highlight_terms,
        );
    }
    let Some(((ma, mb, mc, md), tokens)) = extract_reflow_tokens(&svg) else {
        return rasterize_ayah_slide_for_edition(
            edition,
            surah,
            ayah,
            (view_w * px_per_pt).round().max(320.0) as u32,
        );
    };
    let text_hex = format!(
        "#{:02x}{:02x}{:02x}",
        text_color.r(),
        text_color.g(),
        text_color.b()
    );
    let highlight_hex = format!(
        "#{:02x}{:02x}{:02x}",
        highlight_color.r(),
        highlight_color.g(),
        highlight_color.b()
    );
    let norm_terms = collect_normalized_terms(highlight_terms);

    const WORD_GAP: f32 = 8.0;
    const MARK_GAP: f32 = 4.5;
    const LINE_GAP: f32 = 5.0;
    const PAD_X: f32 = 10.0;
    const PAD_Y: f32 = 6.0;

    let units = build_slide_units(&tokens, MARK_GAP);
    if units.is_empty() {
        return rasterize_ayah_slide_for_edition(
            edition,
            surah,
            ayah,
            (view_w * px_per_pt).round().max(320.0) as u32,
        );
    }

    let box_w = view_w.max(180.0);
    let box_h = view_h.max(60.0);
    let max_lines = units.len().min(6);

    // Pick the line count that maximizes visual reading scale inside (box_w, box_h),
    // lightly favoring fewer lines when scales are nearly equal.
    let mut best_lines: Vec<Vec<usize>> = vec![(0..units.len()).collect()];
    let mut best_score = -1.0f32;
    let mut best_canvas_w = 100.0f32;
    let mut best_canvas_h = 40.0f32;
    let mut best_metrics: Vec<(f32, f32, f32)> = Vec::new();

    for n_lines in 1..=max_lines {
        let lines = split_units_into_lines(&units, WORD_GAP, n_lines);
        let metrics: Vec<(f32, f32, f32)> = lines
            .iter()
            .map(|l| line_metrics(l, &units, &tokens, WORD_GAP))
            .collect();
        let max_lw = metrics.iter().map(|m| m.0).fold(1.0f32, f32::max);
        let total_lh: f32 = metrics.iter().map(|m| m.1 + m.2).sum::<f32>()
            + LINE_GAP * (lines.len().saturating_sub(1) as f32);
        let cw = max_lw + PAD_X * 2.0;
        let ch = total_lh + PAD_Y * 2.0;
        let fit_scale = (box_w / cw).min(box_h / ch);
        // Cap max scale so short ayahs stay crisp instead of giant, and favor
        // fewer lines when the ayah already fits comfortably across the width.
        let effective_scale = fit_scale.min(4.8);
        let score = effective_scale * (1.0 - 0.12 * (lines.len().saturating_sub(1) as f32));
        if score > best_score {
            best_score = score;
            best_lines = lines;
            best_canvas_w = cw;
            best_canvas_h = ch;
            best_metrics = metrics;
        }
    }

    let max_line_w = best_metrics.iter().map(|m| m.0).fold(1.0f32, f32::max);
    let mut body = String::with_capacity(svg.len() + 2048);
    let mut cursor_y = PAD_Y;

    for (line_idx, line) in best_lines.iter().enumerate() {
        let (lw, above, below) = best_metrics[line_idx];
        let baseline_y = cursor_y + above;
        let is_last = line_idx + 1 == best_lines.len();
        let extra = (max_line_w - lw).max(0.0);

        // Full-justify non-last lines with >= 3 units when spacing stays natural;
        // otherwise center cleanly.
        let (mut cursor_right, eff_gap) = if !is_last && line.len() >= 3 {
            let gap_boost = extra / (line.len() as f32 - 1.0);
            if gap_boost <= 14.0 {
                (PAD_X + max_line_w, WORD_GAP + gap_boost)
            } else {
                (PAD_X + (max_line_w + lw) * 0.5, WORD_GAP)
            }
        } else {
            (PAD_X + (max_line_w + lw) * 0.5, WORD_GAP)
        };

        for &uidx in line {
            let u = &units[uidx];
            for (tpos, &tidx) in u.token_indices.iter().enumerate() {
                if tpos > 0 {
                    cursor_right -= u.gap_after_first;
                }
                let t = &tokens[tidx];
                let dx = cursor_right - t.right;
                let dy = baseline_y - t.ref_y;
                let hex = if !t.is_mark && word_matches_terms(t.rasm.as_deref(), &norm_terms) {
                    &highlight_hex
                } else {
                    &text_hex
                };
                let colored_xml = recolor_svg_fills(t.raw_xml, hex);
                body.push_str(&format!(
                    r#"<g transform="translate({dx:.3} {dy:.3})" fill="{hex}"><g transform="matrix({ma} {mb} {mc} {md} 0 0)" fill="{hex}">{colored_xml}</g></g>"#
                ));
                cursor_right -= t.width();
            }
            cursor_right -= eff_gap;
        }
        cursor_y += above + below + LINE_GAP;
    }

    let reflowed_svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:ayah="https://quranpedia.net" version="1.1" viewBox="0 0 {best_canvas_w:.2} {best_canvas_h:.2}" width="{best_canvas_w:.2}" height="{best_canvas_h:.2}">{body}</svg>"#
    );

    let options = usvg::Options::default();
    let tree = usvg::Tree::from_str(&reflowed_svg, &options).ok()?;
    let fit_px =
        ((box_w / best_canvas_w).min(box_h / best_canvas_h) * px_per_pt.max(1.0)).clamp(0.5, 6.0);
    let pixel_width = ((best_canvas_w * fit_px).ceil() as u32).clamp(160, 2400);
    let scale = pixel_width as f32 / best_canvas_w;
    let pixel_height = ((best_canvas_h * scale).ceil() as u32).clamp(1, 1400);
    let mut pixmap = Pixmap::new(pixel_width, pixel_height)?;
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );

    // Preserve full RGB so normal words render in `text_color` and gharib words
    // render directly in `highlight_color` (gold).
    Some(ColorImage::from_rgba_premultiplied(
        [pixel_width as usize, pixel_height as usize],
        pixmap.data(),
    ))
}

fn rasterize_full_page(svg: &str) -> Option<ColorImage> {
    let options = usvg::Options::default();
    let tree = usvg::Tree::from_str(svg, &options).ok()?;
    let size = tree.size();
    let w_units = size.width().max(1.0);
    let h_units = size.height().max(1.0);
    let scale = PAGE_RASTER_WIDTH as f32 / w_units;
    let pixel_width = PAGE_RASTER_WIDTH.max(1);
    let pixel_height = ((h_units * scale).ceil() as u32).clamp(1, 3000);
    let mut pixmap = Pixmap::new(pixel_width, pixel_height)?;
    let transform = Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some(ColorImage::from_rgba_premultiplied(
        [pixel_width as usize, pixel_height as usize],
        pixmap.data(),
    ))
}

/// Parse normalized clickable bounding boxes for every ayah fragment on a page SVG.
///
/// Preserves the entire SVG document (all `<defs>` and parent `<g transform>`
/// nodes) while isolating each fragment range—the same technique used by
/// `build_page_arts`—so hitboxes line up 1:1 with the rendered Mushaf image.
fn extract_page_hitboxes(svg: &str) -> Vec<PageAyahHitbox> {
    let Ok(doc) = roxmltree::Document::parse(svg) else {
        return Vec::new();
    };
    let root = doc.root_element();
    let (vb_x, vb_y, vb_w, vb_h) = root
        .attribute("viewBox")
        .and_then(|vb| {
            let nums: Vec<f32> = vb
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|s| !s.is_empty())
                .filter_map(|s| s.parse::<f32>().ok())
                .collect();
            if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
                Some((nums[0], nums[1], nums[2], nums[3]))
            } else {
                None
            }
        })
        .unwrap_or((0.0, 0.0, PAGE_SVG_WIDTH as f32, PAGE_SVG_HEIGHT as f32));

    type AyahRange = (usize, usize, Option<(u8, u16)>);
    let mut ranges: Vec<AyahRange> = Vec::new();
    for node in doc.descendants() {
        if !node.is_element() || node.tag_name().name() != "g" {
            continue;
        }
        let class = node.attribute("class").unwrap_or("");
        if let Some(key_text) = node.attribute("data-ayah-key") {
            // Accept any annotated ayah group (ayah-fragment, ayah-mark, or other variant classes).
            if let Some((surah, ayah)) = parse_ayah_key(key_text) {
                let r = node.range();
                ranges.push((r.start, r.end, Some((surah, ayah))));
            }
        } else if class == "surah-name" || class == "basmalah" {
            let r = node.range();
            ranges.push((r.start, r.end, None));
        }
    }
    if ranges.is_empty() {
        return Vec::new();
    }
    ranges.sort_by_key(|r| r.0);

    let options = usvg::Options::default();
    let mut out = Vec::new();
    let mut filtered = String::with_capacity(svg.len());

    // Compute exact page-space bbox for each individual fragment/mark.
    for (keep_idx, &(_, _, keep_meta)) in ranges.iter().enumerate() {
        let Some((surah, ayah)) = keep_meta else {
            continue;
        };
        filtered.clear();
        let mut cursor = 0usize;
        for (i, &(start, end, _)) in ranges.iter().enumerate() {
            if i == keep_idx || start < cursor || end > svg.len() {
                continue;
            }
            filtered.push_str(&svg[cursor..start]);
            cursor = end;
        }
        filtered.push_str(&svg[cursor..]);

        let Ok(tree) = usvg::Tree::from_str(&filtered, &options) else {
            continue;
        };
        let Some(bbox) = tree.root().abs_bounding_box() else {
            continue;
        };
        let x0 = ((bbox.left() - vb_x) / vb_w).clamp(0.0, 1.0);
        let y0 = ((bbox.top() - vb_y) / vb_h).clamp(0.0, 1.0);
        let x1 = ((bbox.right() - vb_x) / vb_w).clamp(0.0, 1.0);
        let y1 = ((bbox.bottom() - vb_y) / vb_h).clamp(0.0, 1.0);
        if x1 > x0 && y1 > y0 {
            out.push(PageAyahHitbox {
                surah,
                ayah,
                rect: [x0, y0, x1, y1],
            });
        }
    }
    log::info!(
        "extracted {} clickable ayah hitboxes for Mushaf SVG page",
        out.len()
    );
    out
}

/// Split a page SVG into one cropped SVG per ayah it contains.
fn build_page_arts(svg: &str) -> HashMap<u32, AyahArt> {
    let Ok(doc) = roxmltree::Document::parse(svg) else {
        return HashMap::new();
    };
    let mut ranges: Vec<(usize, usize, Option<u32>)> = Vec::new();
    let mut keys: Vec<u32> = Vec::new();
    for node in doc.descendants() {
        if !node.is_element() || node.tag_name().name() != "g" {
            continue;
        }
        let class = node.attribute("class").unwrap_or("");
        if let Some(key_text) = node.attribute("data-ayah-key") {
            if (class == "ayah-fragment" || class == "ayah-mark")
                && let Some((surah, ayah)) = parse_ayah_key(key_text)
            {
                let key = ayah_key(surah, ayah);
                keys.push(key);
                let range = node.range();
                ranges.push((range.start, range.end, Some(key)));
            }
        } else if class == "surah-name" || class == "basmalah" {
            let range = node.range();
            ranges.push((range.start, range.end, None));
        }
    }
    keys.sort_unstable();
    keys.dedup();
    if keys.is_empty() {
        return HashMap::new();
    }
    ranges.sort_by_key(|range| range.0);

    let options = usvg::Options::default();
    let mut arts = HashMap::new();
    let mut filtered = String::with_capacity(svg.len());
    for &key in &keys {
        filtered.clear();
        let mut cursor = 0usize;
        for &(start, end, keep_for) in &ranges {
            if start < cursor || end > svg.len() {
                continue;
            }
            if keep_for == Some(key) {
                continue;
            }
            filtered.push_str(&svg[cursor..start]);
            cursor = end;
        }
        filtered.push_str(&svg[cursor..]);
        let Ok(tree) = usvg::Tree::from_str(&filtered, &options) else {
            continue;
        };
        let Some(bbox) = tree.root().abs_bounding_box() else {
            continue;
        };
        let min_x = (bbox.left() - CROP_PADDING).max(0.0);
        let min_y = (bbox.top() - CROP_PADDING).max(0.0);
        let max_x = (bbox.right() + CROP_PADDING).min(PAGE_SVG_WIDTH as f32);
        let max_y = (bbox.bottom() + CROP_PADDING).min(PAGE_SVG_HEIGHT as f32);
        let width = max_x - min_x;
        let height = max_y - min_y;
        if width <= 0.0 || height <= 0.0 {
            continue;
        }
        arts.insert(
            key,
            AyahArt {
                svg: filtered.clone(),
                bbox: (min_x, min_y, max_x, max_y),
                aspect: width / height,
            },
        );
    }
    arts
}

fn rasterize(art: &AyahArt) -> Option<ColorImage> {
    let options = usvg::Options::default();
    let tree = usvg::Tree::from_str(&art.svg, &options).ok()?;
    let (min_x, min_y, max_x, max_y) = art.bbox;
    let width_units = (max_x - min_x).max(0.01);
    let height_units = (max_y - min_y).max(0.01);
    let scale = RASTER_WIDTH as f32 / width_units;
    let pixel_width = RASTER_WIDTH.max(1);
    let pixel_height = ((height_units * scale).ceil() as u32).clamp(1, 6000);
    let mut pixmap = Pixmap::new(pixel_width, pixel_height)?;
    let transform =
        Transform::from_scale(scale, scale).post_translate(-min_x * scale, -min_y * scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some(ColorImage::from_rgba_premultiplied(
        [pixel_width as usize, pixel_height as usize],
        pixmap.data(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_and_parses_keys() {
        assert_eq!(ayah_key(4, 12), 4012);
        assert_eq!(split_key(4012), (4, 12));
        assert_eq!(parse_ayah_key("114:6"), Some((114, 6)));
        assert_eq!(parse_ayah_key("nope"), None);
    }

    #[test]
    fn surah_and_juz_page_lookup() {
        assert_eq!(surah_start_page(1), 1);
        assert_eq!(surah_start_page(18), 293);
        assert_eq!(surah_start_page(114), 604);
        assert_eq!(juz_for_page(1), 1);
        assert_eq!(juz_for_page(293), 15);
        assert_eq!(juz_for_page(604), 30);
    }

    #[test]
    fn parses_both_riwayah_polygon_formats() {
        // Real `warsh/150.json` SVG path format with two `M ... Z` subpaths.
        let svg_150 = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-6 0 345 550"></svg>"#;
        let json_150 = br#"[{"surahNumber":6,"ayahNumber":159,"polygon":"M -6.0 1.75 L 338.0 1.75 L 338.0 115.0 L -6.0 115.0 Z M 243.22 115.0 L 338.0 115.0 L 338.0 150.5 L 243.22 150.5 Z"}]"#;
        let hb_150 = parse_riwayah_polygon_hitboxes(svg_150, json_150);
        assert_eq!(hb_150.len(), 2);
        assert_eq!((hb_150[0].surah, hb_150[0].ayah), (6, 159));
        assert_eq!((hb_150[1].surah, hb_150[1].ayah), (6, 159));
        assert!(hb_150[1].rect[0] > 0.7);

        // Opening-page `x,y` point list format (`warsh/001.json`).
        let svg_1 = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 250 300"></svg>"#;
        let json_1 = br#"[{"surahNumber":1,"ayahNumber":1,"polygon":"213,38 66,38 66,70 213,70"}]"#;
        let hb_1 = parse_riwayah_polygon_hitboxes(svg_1, json_1);
        assert_eq!(hb_1.len(), 1);
        assert_eq!((hb_1[0].surah, hb_1[0].ayah), (1, 1));
    }
}
