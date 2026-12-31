//! Tajweed color-coding powered by `quran-ws` QTD1 schemes and
//! `quran-svg-elements` v2.0.1 letter-level SVG pages.
//!
//! Runs completely independently of `src/quran_svg.rs` so the existing Mushaf
//! and ayah slide renderers remain 100% untouched. When disabled, offline
//! without cached data, or still loading, callers seamlessly fall back to
//! the standard renderer.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use eframe::egui::{Color32, ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;

use crate::api::USER_AGENT;

const TAJWEED_SCHEME_URLS: &[&str] = &[
    "https://cdn.jsdelivr.net/npm/@quran.ws/tajweed-schemes@0.3.0/draws/dar-al-maarifa.qtd",
    "https://cdn.quran.ws/tajweed/v0.3.0/dar-al-maarifa.qtd",
];
const TAJWEED_SCHEME_FILE: &str = "dar-al-maarifa.qtd";
const LETTERS_BASE_URL: &str = "https://cdn.quran.ws/svg/elements/v2.0.1/letters/pages";

const PAGE_RASTER_WIDTH: u32 = 860;
#[allow(dead_code)]
const AYAH_RASTER_WIDTH: u32 = 1080;
const MAX_QTD_BYTES: usize = 16 * 1024 * 1024;
const PAGE_TEXTURE_CACHE_CAP: usize = 4;
const AYAH_TEXTURE_CACHE_CAP: usize = 6;
const RAW_SVG_CACHE_CAP: usize = 4;

/// Parsed rule entry for one word.
#[derive(Debug, Clone, Copy)]
struct TajweedRule {
    first: u8,
    last: u8,
    marks_only: bool,
    color: [u8; 3],
}

/// Decoded `QTD1` binary tajweed scheme.
#[derive(Clone)]
struct TajweedScheme {
    colors: Vec<[u8; 3]>,
    ayah_counts: Vec<u16>,
    ayah_starts: Vec<u32>,
    records: Vec<[u8; 4]>,
    surah_base_ayah: Vec<usize>,
    legend: Vec<(String, [u8; 3])>,
}

impl TajweedScheme {
    fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 16 || bytes.len() > MAX_QTD_BYTES {
            return None;
        }
        if &bytes[0..4] != b"QTD1" {
            return None;
        }
        let version = bytes[4];
        let class_count = bytes[5] as usize;
        if version != 1 || class_count > 127 {
            return None;
        }
        let surah_count = u16::from_le_bytes([bytes[6], bytes[7]]) as usize;
        let record_count = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        let header_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
        if header_len % 4 != 0 {
            return None;
        }

        let mut pos = 16usize;
        let header_end = pos.checked_add(header_len)?;
        let header_bytes = bytes.get(pos..header_end)?;
        let header_str = std::str::from_utf8(header_bytes).ok()?.trim_end();
        pos = header_end;

        // 1. Colours: class_count * u32 (`0xRRGGBBAA`).
        let colors_bytes = class_count.checked_mul(4)?;
        let colors_end = pos.checked_add(colors_bytes)?;
        let mut colors = Vec::with_capacity(class_count);
        for chunk in bytes.get(pos..colors_end)?.chunks_exact(4) {
            let c = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            let r = ((c >> 24) & 0xFF) as u8;
            let g = ((c >> 16) & 0xFF) as u8;
            let b = ((c >> 8) & 0xFF) as u8;
            colors.push([r, g, b]);
        }
        pos = colors_end;

        // 2. Ayah counts: surah_count * u16, zero-padded to multiple of 4 bytes.
        let ac_raw = surah_count.checked_mul(2)?;
        let ac_padded = (ac_raw + 3) & !3;
        let ac_end = pos.checked_add(ac_padded)?;
        let ac_slice = bytes.get(pos..ac_end)?;
        let mut ayah_counts = Vec::with_capacity(surah_count);
        let mut surah_base_ayah = Vec::with_capacity(surah_count);
        let mut total_ayahs = 0usize;
        for i in 0..surah_count {
            let count = u16::from_le_bytes([ac_slice[i * 2], ac_slice[i * 2 + 1]]);
            surah_base_ayah.push(total_ayahs);
            ayah_counts.push(count);
            total_ayahs += count as usize;
        }
        pos = ac_end;

        // 3. Ayah starts: (total_ayahs + 1) * u32.
        let starts_count = total_ayahs.checked_add(1)?;
        let starts_bytes = starts_count.checked_mul(4)?;
        let starts_end = pos.checked_add(starts_bytes)?;
        let mut ayah_starts = Vec::with_capacity(starts_count);
        let mut prev = 0u32;
        for (idx, chunk) in bytes.get(pos..starts_end)?.chunks_exact(4).enumerate() {
            let v = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            if idx == 0 && v != 0 {
                return None;
            }
            if v < prev {
                return None;
            }
            prev = v;
            ayah_starts.push(v);
        }
        if prev as usize != record_count {
            return None;
        }
        pos = starts_end;

        // 4. Records: record_count * 4 bytes.
        let rec_bytes = record_count.checked_mul(4)?;
        let rec_end = pos.checked_add(rec_bytes)?;
        if rec_end != bytes.len() {
            return None;
        }
        let mut records = Vec::with_capacity(record_count);
        for chunk in bytes[pos..rec_end].chunks_exact(4) {
            let word = chunk[0];
            let first = chunk[1];
            let last = chunk[2];
            let class_idx = (chunk[3] & 0x7F) as usize;
            if word == 0 || first > last || class_idx >= class_count {
                return None;
            }
            records.push([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }

        let legend = parse_header_legend(header_str);
        Some(Self {
            colors,
            ayah_counts,
            ayah_starts,
            records,
            surah_base_ayah,
            legend,
        })
    }

    fn ayah_rules(&self, surah: u8, ayah: u16) -> HashMap<u8, Vec<TajweedRule>> {
        let mut map: HashMap<u8, Vec<TajweedRule>> = HashMap::new();
        if surah == 0 || ayah == 0 {
            return map;
        }
        let s_idx = (surah - 1) as usize;
        if s_idx >= self.ayah_counts.len() {
            return map;
        }
        let a_idx = (ayah - 1) as usize;
        if a_idx >= self.ayah_counts[s_idx] as usize {
            return map;
        }
        let global_ayah = self.surah_base_ayah[s_idx] + a_idx;
        if global_ayah + 1 >= self.ayah_starts.len() {
            return map;
        }
        let start = self.ayah_starts[global_ayah] as usize;
        let end = self.ayah_starts[global_ayah + 1] as usize;
        for rec in &self.records[start..end.min(self.records.len())] {
            let word = rec[0];
            let first = rec[1];
            let last = rec[2];
            let marks_only = (rec[3] & 0x80) != 0;
            let class_idx = (rec[3] & 0x7F) as usize;
            if let Some(&color) = self.colors.get(class_idx) {
                map.entry(word).or_default().push(TajweedRule {
                    first,
                    last,
                    marks_only,
                    color,
                });
            }
        }
        map
    }
}

fn parse_header_legend(header_json: &str) -> Vec<(String, [u8; 3])> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(header_json) else {
        return default_legend();
    };
    let Some(entries) = val.get("legend").and_then(|v| v.as_array()) else {
        return default_legend();
    };
    let mut out = Vec::new();
    for entry in entries {
        let label = entry
            .get("label")
            .and_then(|l| l.get("ar").and_then(|s| s.as_str()).or_else(|| l.as_str()))
            .unwrap_or("")
            .trim();
        let hex = entry.get("color").and_then(|c| c.as_str()).unwrap_or("");
        if let Some(rgb) = parse_hex_rgb(hex)
            && !label.is_empty()
        {
            out.push((label.to_owned(), rgb));
        }
    }
    if out.is_empty() {
        default_legend()
    } else {
        out
    }
}

fn default_legend() -> Vec<(String, [u8; 3])> {
    vec![
        ("مد لازم (6)".to_owned(), [0xA4, 0x00, 0x35]),
        ("مد واجب (4-5)".to_owned(), [0xD9, 0x0B, 0x45]),
        ("مد جائز (2-6)".to_owned(), [0xE4, 0x72, 0x00]),
        ("غنة وإخفاء".to_owned(), [0x1F, 0x99, 0x55]),
        ("إدغام / غير منطوق".to_owned(), [0x9E, 0x9E, 0x9E]),
        ("قلقلة".to_owned(), [0x00, 0x8F, 0xC8]),
    ]
}

fn parse_hex_rgb(hex: &str) -> Option<[u8; 3]> {
    let s = hex.trim().trim_start_matches('#');
    if s.len() >= 6 {
        let r = u8::from_str_radix(&s[0..2], 16).ok()?;
        let g = u8::from_str_radix(&s[2..4], 16).ok()?;
        let b = u8::from_str_radix(&s[4..6], 16).ok()?;
        Some([r, g, b])
    } else {
        None
    }
}

fn adjust_color_for_bg(rgb: [u8; 3], is_dark: bool) -> [u8; 3] {
    if !is_dark {
        return rgb;
    }
    let [r, g, b] = rgb;
    let lum = 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32;
    if lum >= 105.0 {
        return rgb;
    }
    // Gently lift very dark inks (e.g. deep blue/maroon/gray) so they stay vivid on dark themes.
    let lift = ((125.0 - lum) / 255.0).clamp(0.18, 0.58);
    let blend = |c: u8| -> u8 {
        (c as f32 + (255.0 - c as f32) * lift)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    [blend(r), blend(g), blend(b)]
}

fn hex_str(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

fn is_white_like_fill(val: &str) -> bool {
    let l = val.trim().to_ascii_lowercase();
    matches!(
        l.as_str(),
        "#fff" | "#ffffff" | "white" | "none" | "transparent"
    )
}

#[derive(Hash, Eq, PartialEq, Clone, Copy)]
struct PageCacheKey {
    page: u16,
    ink_rgba: [u8; 4],
    is_dark: bool,
}

#[derive(Hash, Eq, PartialEq, Clone, Copy)]
struct AyahCacheKey {
    surah: u8,
    ayah: u16,
    page: u16,
    view_w: u16,
    view_h: u16,
    px_per_pt_100: u16,
    ink_rgba: [u8; 4],
    is_dark: bool,
}

enum WorkerReq {
    SetOffline(bool),
    RenderPage {
        key: PageCacheKey,
        ink: Color32,
        is_dark: bool,
    },
    RenderAyah {
        key: AyahCacheKey,
        ink: Color32,
        is_dark: bool,
    },
}

enum WorkerResp {
    Legend(Vec<(String, [u8; 3])>),
    PageReady {
        key: PageCacheKey,
        image: ColorImage,
    },
    PageFailed {
        key: PageCacheKey,
        error: String,
    },
    AyahReady {
        key: AyahCacheKey,
        image: ColorImage,
    },
    AyahFailed {
        key: AyahCacheKey,
        error: String,
    },
}

pub struct TajweedManager {
    ctx: Context,
    tx: Sender<WorkerReq>,
    rx: Receiver<WorkerResp>,
    page_textures: HashMap<PageCacheKey, TextureHandle>,
    page_order: VecDeque<PageCacheKey>,
    page_pending: HashSet<PageCacheKey>,
    page_errors: HashMap<u16, String>,
    ayah_textures: HashMap<AyahCacheKey, TextureHandle>,
    ayah_order: VecDeque<AyahCacheKey>,
    ayah_pending: HashSet<AyahCacheKey>,
    ayah_errors: HashMap<(u8, u16), String>,
    legend: Vec<(String, [u8; 3])>,
}

impl TajweedManager {
    pub fn new(ctx: &Context, handle: tokio::runtime::Handle, offline: bool) -> Self {
        let (req_tx, req_rx) = channel::<WorkerReq>();
        let (resp_tx, resp_rx) = channel::<WorkerResp>();
        let repaint_ctx = ctx.clone();

        thread::Builder::new()
            .name("tajweed-worker".to_owned())
            .spawn(move || worker_loop(req_rx, resp_tx, repaint_ctx, handle, offline))
            .ok();

        Self {
            ctx: ctx.clone(),
            tx: req_tx,
            rx: resp_rx,
            page_textures: HashMap::new(),
            page_order: VecDeque::new(),
            page_pending: HashSet::new(),
            page_errors: HashMap::new(),
            ayah_textures: HashMap::new(),
            ayah_order: VecDeque::new(),
            ayah_pending: HashSet::new(),
            ayah_errors: HashMap::new(),
            legend: default_legend(),
        }
    }

    pub fn set_offline(&mut self, offline: bool) {
        let _ = self.tx.send(WorkerReq::SetOffline(offline));
        if !offline {
            self.page_errors.clear();
            self.ayah_errors.clear();
        }
    }

    pub fn tick(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                WorkerResp::Legend(items) => {
                    if !items.is_empty() {
                        self.legend = items;
                    }
                }
                WorkerResp::PageReady { key, image } => {
                    self.page_pending.remove(&key);
                    self.page_errors.remove(&key.page);
                    let tex = self.ctx.load_texture(
                        format!(
                            "tajweed-page-{:03}-{:02x}{:02x}{:02x}-{}",
                            key.page,
                            key.ink_rgba[0],
                            key.ink_rgba[1],
                            key.ink_rgba[2],
                            if key.is_dark { "d" } else { "l" }
                        ),
                        image,
                        TextureOptions::LINEAR,
                    );
                    self.page_order.retain(|k| k != &key);
                    self.page_order.push_back(key);
                    self.page_textures.insert(key, tex);
                    while self.page_order.len() > PAGE_TEXTURE_CACHE_CAP {
                        if let Some(old) = self.page_order.pop_front() {
                            self.page_textures.remove(&old);
                        }
                    }
                }
                WorkerResp::PageFailed { key, error } => {
                    self.page_pending.remove(&key);
                    self.page_errors.insert(key.page, error);
                }
                WorkerResp::AyahReady { key, image } => {
                    self.ayah_pending.remove(&key);
                    self.ayah_errors.remove(&(key.surah, key.ayah));
                    let tex = self.ctx.load_texture(
                        format!(
                            "tajweed-ayah-{:03}-{:03}-{:02x}{:02x}{:02x}-{}",
                            key.surah,
                            key.ayah,
                            key.ink_rgba[0],
                            key.ink_rgba[1],
                            key.ink_rgba[2],
                            if key.is_dark { "d" } else { "l" }
                        ),
                        image,
                        TextureOptions::LINEAR,
                    );
                    self.ayah_order.retain(|k| k != &key);
                    self.ayah_order.push_back(key);
                    self.ayah_textures.insert(key, tex);
                    while self.ayah_order.len() > AYAH_TEXTURE_CACHE_CAP {
                        if let Some(old) = self.ayah_order.pop_front() {
                            self.ayah_textures.remove(&old);
                        }
                    }
                }
                WorkerResp::AyahFailed { key, error } => {
                    self.ayah_pending.remove(&key);
                    self.ayah_errors.insert((key.surah, key.ayah), error);
                }
            }
        }
    }

    pub fn page_texture(&mut self, page: u16, ink: Color32, is_dark: bool) -> Option<TextureId> {
        let key = PageCacheKey {
            page,
            ink_rgba: ink.to_array(),
            is_dark,
        };
        if let Some(tex) = self.page_textures.get(&key) {
            return Some(tex.id());
        }
        if !self.page_pending.contains(&key) && !self.page_errors.contains_key(&page) {
            self.page_pending.insert(key);
            let _ = self.tx.send(WorkerReq::RenderPage { key, ink, is_dark });
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ayah_texture(
        &mut self,
        surah: u8,
        ayah: u16,
        page: u16,
        view_w: f32,
        view_h: f32,
        px_per_pt: f32,
        ink: Color32,
        is_dark: bool,
    ) -> Option<TextureHandle> {
        let key = AyahCacheKey {
            surah,
            ayah,
            page,
            view_w: view_w.round().clamp(180.0, 4096.0) as u16,
            view_h: view_h.round().clamp(60.0, 4096.0) as u16,
            px_per_pt_100: (px_per_pt.max(1.0) * 100.0).round().clamp(50.0, 600.0) as u16,
            ink_rgba: ink.to_array(),
            is_dark,
        };
        if let Some(tex) = self.ayah_textures.get(&key) {
            return Some(tex.clone());
        }
        if !self.ayah_pending.contains(&key) && !self.ayah_errors.contains_key(&(surah, ayah)) {
            self.ayah_pending.insert(key);
            let _ = self.tx.send(WorkerReq::RenderAyah { key, ink, is_dark });
        }
        None
    }

    pub fn is_page_loading(&self, page: u16) -> bool {
        self.page_pending.iter().any(|k| k.page == page)
    }

    pub fn has_ayah_error(&self, surah: u8, ayah: u16) -> bool {
        self.ayah_errors.contains_key(&(surah, ayah))
    }

    #[allow(dead_code)]
    pub fn page_error(&self, page: u16) -> Option<&str> {
        self.page_errors.get(&page).map(String::as_str)
    }

    pub fn offline_ready() -> bool {
        let has_scheme = local_scheme_candidates().iter().any(|p| p.exists());
        let has_page = local_letter_candidates(1).iter().any(|p| p.exists());
        has_scheme && has_page
    }

    pub fn legend_items(&self, is_dark: bool) -> Vec<(String, Color32)> {
        self.legend
            .iter()
            .take(8)
            .map(|(label, rgb)| {
                let c = adjust_color_for_bg(*rgb, is_dark);
                (label.clone(), Color32::from_rgb(c[0], c[1], c[2]))
            })
            .collect()
    }
}

fn cache_root() -> PathBuf {
    crate::cache::cache_dir().join("tajweed")
}

fn worker_loop(
    req_rx: Receiver<WorkerReq>,
    resp_tx: Sender<WorkerResp>,
    ctx: Context,
    handle: tokio::runtime::Handle,
    mut offline: bool,
) {
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(8))
        .timeout(std::time::Duration::from_secs(30))
        .tcp_nodelay(true)
        .pool_idle_timeout(std::time::Duration::from_secs(60))
        .user_agent(USER_AGENT)
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let mut scheme: Option<TajweedScheme> = None;
    let mut raw_svgs: HashMap<u16, String> = HashMap::new();
    let mut raw_order: VecDeque<u16> = VecDeque::new();

    while let Ok(req) = req_rx.recv() {
        match req {
            WorkerReq::SetOffline(v) => {
                offline = v;
            }
            WorkerReq::RenderPage { key, ink, is_dark } => {
                if scheme.is_none() {
                    match load_or_fetch_scheme(&client, &handle, offline) {
                        Ok(s) => {
                            let _ = resp_tx.send(WorkerResp::Legend(s.legend.clone()));
                            scheme = Some(s);
                        }
                        Err(err) => {
                            let _ = resp_tx.send(WorkerResp::PageFailed { key, error: err });
                            ctx.request_repaint();
                            continue;
                        }
                    }
                }
                let svg_res = load_or_fetch_letter_svg(
                    key.page,
                    &mut raw_svgs,
                    &mut raw_order,
                    &client,
                    &handle,
                    offline,
                );
                match svg_res {
                    Ok(raw) => {
                        let s = scheme.as_ref().unwrap();
                        let colored = recolor_letter_svg(&raw, s, ink, is_dark, None);
                        match colored
                            .and_then(|svg| rasterize_svg_rgba(&svg, PAGE_RASTER_WIDTH, 1800))
                        {
                            Some(image) => {
                                let _ = resp_tx.send(WorkerResp::PageReady { key, image });
                            }
                            None => {
                                let _ = resp_tx.send(WorkerResp::PageFailed {
                                    key,
                                    error: "تعذّر رسم صفحة التجويد".to_owned(),
                                });
                            }
                        }
                    }
                    Err(err) => {
                        let _ = resp_tx.send(WorkerResp::PageFailed { key, error: err });
                    }
                }
                ctx.request_repaint();
            }
            WorkerReq::RenderAyah { key, ink, is_dark } => {
                if scheme.is_none() {
                    match load_or_fetch_scheme(&client, &handle, offline) {
                        Ok(s) => {
                            let _ = resp_tx.send(WorkerResp::Legend(s.legend.clone()));
                            scheme = Some(s);
                        }
                        Err(err) => {
                            let _ = resp_tx.send(WorkerResp::AyahFailed { key, error: err });
                            ctx.request_repaint();
                            continue;
                        }
                    }
                }
                let svg_res = load_or_fetch_letter_svg(
                    key.page,
                    &mut raw_svgs,
                    &mut raw_order,
                    &client,
                    &handle,
                    offline,
                );
                match svg_res {
                    Ok(raw) => {
                        let s = scheme.as_ref().unwrap();
                        let colored = recolor_letter_svg(&raw, s, ink, is_dark, None);
                        match colored.and_then(|svg| {
                            rasterize_reflowed_ayah_svg(
                                &svg,
                                key.surah,
                                key.ayah,
                                key.view_w as f32,
                                key.view_h as f32,
                                key.px_per_pt_100 as f32 / 100.0,
                            )
                        }) {
                            Some(image) => {
                                let _ = resp_tx.send(WorkerResp::AyahReady { key, image });
                            }
                            None => {
                                let _ = resp_tx.send(WorkerResp::AyahFailed {
                                    key,
                                    error: "تعذّر رسم آية التجويد".to_owned(),
                                });
                            }
                        }
                    }
                    Err(err) => {
                        let _ = resp_tx.send(WorkerResp::AyahFailed { key, error: err });
                    }
                }
                ctx.request_repaint();
            }
        }
    }
}

fn local_letter_candidates(page: u16) -> Vec<PathBuf> {
    let fname = format!("{page:03}.svg");
    let mut out = vec![
        cache_root().join("letters").join(&fname),
        cache_root().join("letters").join("pages").join(&fname),
        PathBuf::from("assets")
            .join("mushaf")
            .join("letters")
            .join("pages")
            .join(&fname),
        PathBuf::from("assets")
            .join("mushaf")
            .join("letters")
            .join(&fname),
    ];
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        out.push(
            dir.join("assets")
                .join("mushaf")
                .join("letters")
                .join("pages")
                .join(&fname),
        );
        out.push(
            dir.join("assets")
                .join("mushaf")
                .join("letters")
                .join(&fname),
        );
    }
    out
}

fn local_scheme_candidates() -> Vec<PathBuf> {
    let mut out = vec![
        cache_root().join(TAJWEED_SCHEME_FILE),
        PathBuf::from("assets")
            .join("tajweed")
            .join(TAJWEED_SCHEME_FILE),
        PathBuf::from("assets")
            .join("mushaf")
            .join(TAJWEED_SCHEME_FILE),
    ];
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        out.push(dir.join("assets").join("tajweed").join(TAJWEED_SCHEME_FILE));
        out.push(dir.join("assets").join("mushaf").join(TAJWEED_SCHEME_FILE));
    }
    out
}

fn load_or_fetch_scheme(
    client: &reqwest::Client,
    handle: &tokio::runtime::Handle,
    offline: bool,
) -> Result<TajweedScheme, String> {
    for path in local_scheme_candidates() {
        if let Ok(bytes) = fs::read(&path)
            && let Some(parsed) = TajweedScheme::parse(&bytes)
        {
            return Ok(parsed);
        }
    }
    if offline {
        return Err("ملف أحكام التجويد غير محفوظ محليًا".to_owned());
    }
    let dir = cache_root();
    let path = dir.join(TAJWEED_SCHEME_FILE);
    let mut last_err = String::new();
    for url in TAJWEED_SCHEME_URLS {
        let fetched = handle.block_on(async {
            let resp = client.get(*url).send().await.map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("HTTP {}", resp.status()));
            }
            resp.bytes().await.map_err(|e| e.to_string())
        });
        match fetched {
            Ok(bytes) => {
                if let Some(parsed) = TajweedScheme::parse(&bytes) {
                    let _ = fs::create_dir_all(&dir);
                    let _ = fs::write(&path, &bytes);
                    return Ok(parsed);
                }
                last_err = "ملف بيانات التجويد غير صالح".to_owned();
            }
            Err(e) => {
                last_err = e;
            }
        }
    }
    Err(format!("تعذّر تحميل بيانات التجويد: {last_err}"))
}

fn load_or_fetch_letter_svg(
    page: u16,
    cache: &mut HashMap<u16, String>,
    order: &mut VecDeque<u16>,
    client: &reqwest::Client,
    handle: &tokio::runtime::Handle,
    offline: bool,
) -> Result<String, String> {
    if let Some(svg) = cache.get(&page) {
        return Ok(svg.clone());
    }
    let dir = cache_root().join("letters");
    let path = dir.join(format!("{page:03}.svg"));
    let mut local_svg: Option<String> = None;
    for candidate in local_letter_candidates(page) {
        if let Ok(s) = fs::read_to_string(&candidate) {
            local_svg = Some(s);
            break;
        }
    }
    let text = if let Some(s) = local_svg {
        s
    } else if offline {
        return Err(format!(
            "صفحة الحروف {page} غير محفوظة محليًا (ضعها في cache/tajweed/letters)"
        ));
    } else {
        let url = format!("{LETTERS_BASE_URL}/{page:03}.svg");
        let fetched = handle
            .block_on(async {
                let resp = client.get(&url).send().await.map_err(|e| e.to_string())?;
                if !resp.status().is_success() {
                    return Err(format!("HTTP {}", resp.status()));
                }
                resp.text().await.map_err(|e| e.to_string())
            })
            .map_err(|e| format!("تعذّر تحميل صفحة التجويد {page}: {e}"))?;
        let _ = fs::create_dir_all(&dir);
        let _ = fs::write(&path, &fetched);
        fetched
    };
    order.retain(|p| *p != page);
    order.push_back(page);
    cache.insert(page, text.clone());
    while order.len() > RAW_SVG_CACHE_CAP {
        if let Some(old) = order.pop_front() {
            cache.remove(&old);
        }
    }
    Ok(text)
}

/// Recolor a `letters/pages/NNN.svg` using the `QTD1` scheme.
/// When `crop_ayah` is `Some((surah, ayah))`, returns a cropped standalone SVG
/// containing only that ayah's words and marks.
fn recolor_letter_svg(
    raw_svg: &str,
    scheme: &TajweedScheme,
    default_ink: Color32,
    is_dark: bool,
    crop_ayah: Option<(u8, u16)>,
) -> Option<String> {
    let doc = roxmltree::Document::parse(raw_svg).ok()?;
    let default_hex = hex_str([default_ink.r(), default_ink.g(), default_ink.b()]);
    let mut ayah_rules_cache: HashMap<(u8, u16), HashMap<u8, Vec<TajweedRule>>> = HashMap::new();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut kept_target_paths = 0usize;

    for node in doc.descendants() {
        if !node.is_element() {
            continue;
        }
        let tag = node.tag_name().name();
        let is_shape = matches!(
            tag,
            "path" | "rect" | "circle" | "ellipse" | "polygon" | "polyline" | "line"
        );
        if !is_shape {
            continue;
        }

        if let Some((target_s, target_a)) = crop_ayah {
            let belongs = find_word_key(node)
                .map(|(s, a, _)| s == target_s && a == target_a)
                .or_else(|| find_ayah_key(node).map(|(s, a)| s == target_s && a == target_a))
                .unwrap_or(false);
            if !belongs {
                if let Some(attr) = node.attribute_node("display") {
                    let r = attr.range_value();
                    edits.push((r.start, r.end, "none".to_owned()));
                } else {
                    let ins = node.range().start + tag.len() + 1;
                    edits.push((ins, ins, " display=\"none\"".to_owned()));
                }
                continue;
            }
            if tag == "path" {
                kept_target_paths += 1;
            }
        }

        if tag != "path" {
            continue;
        }
        let fill_attr = node.attribute_node("fill");
        if let Some(attr) = fill_attr
            && is_white_like_fill(attr.value())
        {
            continue;
        }
        let mut color_hex = default_hex.clone();
        if let Some((s, a, w)) = find_word_key(node) {
            let entry = ayah_rules_cache
                .entry((s, a))
                .or_insert_with(|| scheme.ayah_rules(s, a));
            if let Some(rules) = entry.get(&w) {
                let at = find_char_offset(node);
                let is_mark = is_mark_node(node);
                if let Some(rgb) = match_tajweed_color(rules, at, is_mark) {
                    color_hex = hex_str(adjust_color_for_bg(rgb, is_dark));
                }
            }
        }
        if let Some(attr) = fill_attr {
            let r = attr.range_value();
            edits.push((r.start, r.end, color_hex));
        } else {
            let ins = node.range().start + tag.len() + 1;
            edits.push((ins, ins, format!(" fill=\"{color_hex}\"")));
        }
    }

    if crop_ayah.is_some() && kept_target_paths == 0 {
        return None;
    }

    edits.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out = raw_svg.to_owned();
    for (start, end, rep) in edits {
        if start <= end && end <= out.len() {
            out.replace_range(start..end, &rep);
        }
    }
    Some(out)
}

fn find_ayah_key(node: roxmltree::Node<'_, '_>) -> Option<(u8, u16)> {
    let mut cur = Some(node);
    while let Some(n) = cur {
        if let Some(ak) = n
            .attribute("data-ayah-key")
            .or_else(|| n.attribute("data-ayah"))
        {
            let mut it = ak.split(':');
            let s = it.next()?.parse::<u8>().ok()?;
            let a = it.next()?.parse::<u16>().ok()?;
            return Some((s, a));
        }
        cur = n.parent();
    }
    None
}

fn find_word_key(node: roxmltree::Node<'_, '_>) -> Option<(u8, u16, u8)> {
    let mut cur = node.parent();
    while let Some(n) = cur {
        if let Some(wk) = n.attribute("data-word-key") {
            let mut it = wk.split(':');
            let s = it.next()?.parse::<u8>().ok()?;
            let a = it.next()?.parse::<u16>().ok()?;
            let w = it.next()?.parse::<u8>().ok()?;
            return Some((s, a, w));
        }
        cur = n.parent();
    }
    None
}

fn find_char_offset(node: roxmltree::Node<'_, '_>) -> Option<u8> {
    if let Some(at) = node.attribute("data-at").and_then(|s| s.parse::<u8>().ok()) {
        return Some(at);
    }
    let mut cur = node.parent();
    while let Some(n) = cur {
        if let Some(at) = n.attribute("data-at").and_then(|s| s.parse::<u8>().ok()) {
            return Some(at);
        }
        if n.attribute("class") == Some("word") {
            break;
        }
        cur = n.parent();
    }
    None
}

fn is_mark_node(node: roxmltree::Node<'_, '_>) -> bool {
    match node.attribute("data-kind") {
        Some("body") => false,
        Some(_) => true,
        None => false,
    }
}

fn match_tajweed_color(rules: &[TajweedRule], at: Option<u8>, is_mark: bool) -> Option<[u8; 3]> {
    let offset = at?;
    for r in rules.iter().rev() {
        if offset >= r.first && offset <= r.last {
            if r.marks_only && !is_mark {
                continue;
            }
            return Some(r.color);
        }
    }
    None
}

fn rasterize_svg_rgba(svg: &str, target_width: u32, max_height: u32) -> Option<ColorImage> {
    let options = usvg::Options::default();
    let tree = usvg::Tree::from_str(svg, &options).ok()?;
    let size = tree.size();
    let w_units = size.width().max(1.0);
    let h_units = size.height().max(1.0);
    let scale = (target_width as f32 / w_units).min(max_height as f32 / h_units);
    let pixel_width = ((w_units * scale).ceil() as u32).clamp(1, target_width.max(1));
    let pixel_height = ((h_units * scale).ceil() as u32).clamp(1, max_height.max(1));
    let mut pixmap = Pixmap::new(pixel_width, pixel_height)?;
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let data = pixmap.take();
    Some(ColorImage::from_rgba_premultiplied(
        [pixel_width as usize, pixel_height as usize],
        &data,
    ))
}

struct ReflowWord {
    word_num: u32,
    is_marker: bool,
    wrapped_xml: String,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    orig_line_mid_y: f32,
}

impl ReflowWord {
    fn width(&self) -> f32 {
        (self.right - self.left).max(0.1)
    }

    fn height(&self) -> f32 {
        (self.bottom - self.top).max(0.1)
    }
}

fn node_has_class(node: roxmltree::Node<'_, '_>, cls: &str) -> bool {
    node.attribute("class")
        .map(|c| c.split_whitespace().any(|t| t == cls))
        .unwrap_or(false)
}

fn parse_word_key_str(s: &str) -> Option<(u8, u16, u32)> {
    let mut it = s.split(':');
    let surah = it.next()?.parse::<u8>().ok()?;
    let ayah = it.next()?.parse::<u16>().ok()?;
    let word = it.next()?.parse::<u32>().ok()?;
    Some((surah, ayah, word))
}

fn wrap_with_ancestor_transforms(node: roxmltree::Node<'_, '_>, raw_xml: &str) -> String {
    let mut transforms: Vec<&str> = Vec::new();
    let mut p = node.parent();
    while let Some(n) = p {
        if let Some(tr) = n.attribute("transform")
            && !tr.trim().is_empty()
        {
            transforms.push(tr);
        }
        p = n.parent();
    }
    let mut wrapped = raw_xml.to_owned();
    for tr in transforms {
        wrapped = format!("<g transform=\"{tr}\">{wrapped}</g>");
    }
    wrapped
}

struct SlideUnit {
    token_indices: Vec<usize>,
    width: f32,
    gap_after_first: f32,
}

fn build_reflow_units(tokens: &[ReflowWord], mark_gap: f32) -> Vec<SlideUnit> {
    let mut units: Vec<SlideUnit> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        if !t.is_marker && i + 1 < tokens.len() && tokens[i + 1].is_marker {
            let m = &tokens[i + 1];
            units.push(SlideUnit {
                token_indices: vec![i, i + 1],
                width: t.width() + mark_gap + m.width(),
                gap_after_first: mark_gap,
            });
            i += 2;
        } else {
            units.push(SlideUnit {
                token_indices: vec![i],
                width: t.width(),
                gap_after_first: 0.0,
            });
            i += 1;
        }
    }
    units
}

fn split_reflow_lines(units: &[SlideUnit], word_gap: f32, n_lines: usize) -> Vec<Vec<usize>> {
    let n = units.len();
    if n == 0 || n_lines <= 1 || n <= 1 {
        return vec![(0..n).collect()];
    }
    let total_w: f32 =
        units.iter().map(|u| u.width).sum::<f32>() + word_gap * (n.saturating_sub(1) as f32);
    let target = total_w / (n_lines as f32);
    let mut lines: Vec<Vec<usize>> = Vec::with_capacity(n_lines);
    let mut cur: Vec<usize> = Vec::new();
    let mut cur_w = 0.0_f32;
    for (i, u) in units.iter().enumerate() {
        let next_w = if cur.is_empty() {
            u.width
        } else {
            cur_w + word_gap + u.width
        };
        let remaining_lines = n_lines.saturating_sub(lines.len() + 1);
        let remaining_units = n.saturating_sub(i);
        let should_break = !cur.is_empty()
            && remaining_lines > 0
            && (remaining_units <= remaining_lines
                || (cur_w >= target * 0.65 && (next_w - target).abs() > (target - cur_w).abs()));
        if should_break {
            lines.push(std::mem::take(&mut cur));
            cur.push(i);
            cur_w = u.width;
        } else {
            cur.push(i);
            cur_w = next_w;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

fn reflow_line_metrics(
    line: &[usize],
    units: &[SlideUnit],
    tokens: &[ReflowWord],
    word_gap: f32,
) -> (f32, f32, f32) {
    let mut width = 0.0_f32;
    let mut above = 0.0_f32;
    let mut below = 0.0_f32;
    for (pos, &uidx) in line.iter().enumerate() {
        let u = &units[uidx];
        if pos > 0 {
            width += word_gap;
        }
        width += u.width;
        for &tidx in &u.token_indices {
            let t = &tokens[tidx];
            above = above.max(t.orig_line_mid_y - t.top);
            below = below.max(t.bottom - t.orig_line_mid_y);
        }
    }
    (width, above, below)
}

fn rasterize_reflowed_ayah_svg(
    colored_svg: &str,
    target_s: u8,
    target_a: u16,
    view_w: f32,
    view_h: f32,
    px_per_pt: f32,
) -> Option<ColorImage> {
    let doc = roxmltree::Document::parse(colored_svg).ok()?;
    let options = usvg::Options::default();
    let ayah_prefix = format!("{target_s}:{target_a}");
    let mut tokens: Vec<ReflowWord> = Vec::new();

    for node in doc.descendants() {
        if !node.is_element() {
            continue;
        }
        let is_word = node_has_class(node, "word")
            && node
                .attribute("data-word-key")
                .and_then(parse_word_key_str)
                .map(|(s, a, _)| s == target_s && a == target_a)
                .unwrap_or(false);
        let is_marker = !is_word
            && (node_has_class(node, "ayah-mark") || node_has_class(node, "ayah-end"))
            && node
                .attribute("data-ayah-key")
                .or_else(|| node.attribute("data-ayah"))
                .map(|ak| ak == ayah_prefix)
                .unwrap_or(false);

        if !is_word && !is_marker {
            continue;
        }

        let word_num = if is_word {
            node.attribute("data-word-key")
                .and_then(parse_word_key_str)
                .map(|(_, _, w)| w)
                .unwrap_or(0)
        } else {
            u32::MAX
        };

        let raw_xml = &colored_svg[node.range()];
        let wrapped_xml = wrap_with_ancestor_transforms(node, raw_xml);
        let probe = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:ayah=\"https://quranpedia.net\" viewBox=\"0 0 1000 1000\">{wrapped_xml}</svg>"
        );
        let Ok(tree) = usvg::Tree::from_str(&probe, &options) else {
            continue;
        };
        let Some(bbox) = tree.root().abs_bounding_box() else {
            continue;
        };
        let w = bbox.right() - bbox.left();
        let h = bbox.bottom() - bbox.top();
        if !w.is_finite() || !h.is_finite() || w < 0.05 || h < 0.05 {
            continue;
        }
        let mid_y = (bbox.top() + bbox.bottom()) * 0.5;
        tokens.push(ReflowWord {
            word_num,
            is_marker,
            wrapped_xml,
            left: bbox.left(),
            right: bbox.right(),
            top: bbox.top(),
            bottom: bbox.bottom(),
            orig_line_mid_y: mid_y,
        });
    }

    if tokens.is_empty() {
        return None;
    }

    // Filter out any extreme stray ornament that doesn't match word scale.
    let mut heights: Vec<f32> = tokens.iter().map(ReflowWord::height).collect();
    heights.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median_h = heights[heights.len() / 2].max(1.0);
    tokens.retain(|t| t.height() <= median_h * 4.0);
    if tokens.is_empty() {
        return None;
    }

    // Cluster tokens onto their original Mushaf lines to preserve exact calligraphy baseline.
    let mut line_centers: Vec<f32> = Vec::new();
    let mut token_line_idx: Vec<usize> = vec![0; tokens.len()];
    for (i, t) in tokens.iter().enumerate() {
        let mut best_line: Option<(usize, f32)> = None;
        for (li, &cy) in line_centers.iter().enumerate() {
            let dist = (t.orig_line_mid_y - cy).abs();
            if dist <= median_h * 0.9 {
                match best_line {
                    None => best_line = Some((li, dist)),
                    Some((_, bd)) if dist < bd => best_line = Some((li, dist)),
                    _ => {}
                }
            }
        }
        if let Some((li, _)) = best_line {
            token_line_idx[i] = li;
            line_centers[li] = (line_centers[li] + t.orig_line_mid_y) * 0.5;
        } else {
            let li = line_centers.len();
            line_centers.push(t.orig_line_mid_y);
            token_line_idx[i] = li;
        }
    }
    for (i, t) in tokens.iter_mut().enumerate() {
        t.orig_line_mid_y = line_centers[token_line_idx[i]];
    }

    // Sort in reading order (word 1, 2, ..., ayah marker last).
    tokens.sort_by_key(|t| (t.is_marker, t.word_num));

    // Exact 1:1 layout constants matching `src/quran_svg.rs::rasterize_ayah_slide_reflow`.
    const WORD_GAP: f32 = 8.0;
    const MARK_GAP: f32 = 4.5;
    const LINE_GAP: f32 = 5.0;
    const PAD_X: f32 = 10.0;
    const PAD_Y: f32 = 6.0;

    let units = build_reflow_units(&tokens, MARK_GAP);
    if units.is_empty() {
        return None;
    }

    let box_w = view_w.max(180.0);
    let box_h = view_h.max(60.0);
    let max_lines = units.len().min(6);

    let mut best_lines: Vec<Vec<usize>> = vec![(0..units.len()).collect()];
    let mut best_score = -1.0_f32;
    let mut best_canvas_w = 100.0_f32;
    let mut best_canvas_h = 40.0_f32;
    let mut best_metrics: Vec<(f32, f32, f32)> = Vec::new();

    for n_lines in 1..=max_lines {
        let lines = split_reflow_lines(&units, WORD_GAP, n_lines);
        let metrics: Vec<(f32, f32, f32)> = lines
            .iter()
            .map(|l| reflow_line_metrics(l, &units, &tokens, WORD_GAP))
            .collect();
        let max_lw = metrics.iter().map(|m| m.0).fold(1.0_f32, f32::max);
        let total_lh: f32 = metrics.iter().map(|m| m.1 + m.2).sum::<f32>()
            + LINE_GAP * (lines.len().saturating_sub(1) as f32);
        let cw = max_lw + PAD_X * 2.0;
        let ch = total_lh + PAD_Y * 2.0;
        let fit_scale = (box_w / cw).min(box_h / ch);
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

    let max_line_w = best_metrics.iter().map(|m| m.0).fold(1.0_f32, f32::max);
    let mut body = String::with_capacity(colored_svg.len().min(65536) + 2048);
    let mut cursor_y = PAD_Y;

    for (line_idx, line) in best_lines.iter().enumerate() {
        let (lw, above, below) = best_metrics[line_idx];
        let baseline_y = cursor_y + above;
        let is_last = line_idx + 1 == best_lines.len();
        let extra = (max_line_w - lw).max(0.0);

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
                let dy = baseline_y - t.orig_line_mid_y;
                body.push_str(&format!(
                    "<g transform=\"translate({dx:.3} {dy:.3})\">{}</g>",
                    t.wrapped_xml
                ));
                cursor_right -= t.width();
            }
            cursor_right -= eff_gap;
        }
        cursor_y += above + below + LINE_GAP;
    }

    let reflowed_svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:ayah=\"https://quranpedia.net\" version=\"1.1\" viewBox=\"0 0 {best_canvas_w:.2} {best_canvas_h:.2}\" width=\"{best_canvas_w:.2}\" height=\"{best_canvas_h:.2}\">{body}</svg>"
    );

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
    let data = pixmap.take();
    Some(ColorImage::from_rgba_premultiplied(
        [pixel_width as usize, pixel_height as usize],
        &data,
    ))
}
