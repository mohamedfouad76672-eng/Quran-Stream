//! Application state, playback coordination, catalog management, and the
//! eframe entry point.

use std::collections::{HashMap, HashSet, VecDeque};

use rodio::Source as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Context, Id, Key, KeyboardShortcut, Modifiers};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::api::models::{style_key, style_label};
use crate::api::quran_text::{self, SurahText};
use crate::api::tafsir::{self, AyahTafsirBundle};
use crate::api::{
    ApiClient, AudioLocator, AudioQuery, AyahTiming, PlaybackMode, Reciter, Source, ayah_at_ms,
    resolve_audio_url, timing_for_ayah, timings_total_duration_ms,
};
use crate::audio::queue::{PlaybackQueue, QueueAction, RepeatMode, RepeatTimes};
use crate::audio::stream::{CacheSink, OpenedStream, StreamRequest, open_stream};
use crate::audio::{AudioPlayer, OutputDevice, output_devices};
use crate::cache::{
    CATALOG_TTL, CatalogMemoryCache, CatalogStore, DiskCache, ayah_cache_key, catalog_cache_dir,
    full_surah_cache_key, settings_path, unix_now,
};
use crate::data::{SurahMeta, ayah_count, surah_meta};
use crate::quran_svg::QuranSvg;
use crate::ui::player_bar;
use crate::ui::theme::{Theme, ThemeKind};
use crate::ui::{i18n, icons, logo, nav, num, settings, surah_names, tabs, theme, titlebar};
use serde::{Deserialize, Serialize};

/// Stable programmatic app id (window class / persistence). The visible
/// window title is localized in [`App::new`] via `i18n::t("app.name")`.
pub const APP_NAME: &str = "Quran Stream";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
/// How many ayah MP3s stay in RAM for instant replay/advance.
pub const AYAH_MEMORY_CAP: usize = 5;
pub const RADIO_EGYPT_URL: &str = "https://stream.radiojar.com/8s5u5tpdtwzuv";
pub const RADIO_SAUDI_URL: &str = "https://stream.radiojar.com/0tpy1h0kxtzuv";
pub const SEARCH_FIELD_ID: &str = "sidebar-search";

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

/// Bottom navigation destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Listen,
    /// Offline full-page Mushaf reader (the only Quran reading surface).
    Mushaf,
    Favorites,
    Playlists,
    History,
    Downloads,
}

impl Tab {
    pub const fn index(self) -> u8 {
        match self {
            Self::Listen => 0,
            Self::Mushaf => 1,
            Self::Favorites => 2,
            Self::Playlists => 3,
            Self::History => 4,
            Self::Downloads => 5,
        }
    }

    pub const fn from_index(index: u8) -> Self {
        match index {
            1 => Self::Mushaf,
            2 => Self::Favorites,
            3 => Self::Playlists,
            4 => Self::History,
            5 => Self::Downloads,
            _ => Self::Listen,
        }
    }
}

/// Sessions older than 30 days prompt the user before resuming.
pub const SESSION_MAX_AGE_SECS: u64 = 30 * 24 * 60 * 60;
const SESSION_SAVE_INTERVAL: Duration = Duration::from_secs(5);

pub struct App {
    pub ctx: Context,
    pub theme: Theme,
    pub settings: Settings,

    // network + events
    pub(crate) rt: tokio::runtime::Runtime,
    api: ApiClient,
    events_tx: UnboundedSender<AppEvent>,
    events_rx: UnboundedReceiver<AppEvent>,

    // audio + storage
    pub player: AudioPlayer,
    pub cache: DiskCache,
    catalog_store: CatalogStore,
    catalog_mem: CatalogMemoryCache,
    pub output_devices: Vec<OutputDevice>,

    // catalog
    pub catalogs: [SourceCatalog; 2],
    pub catalog_refreshing: [bool; 2],
    pub reciters: Vec<Reciter>,
    pub filter: Option<Source>,
    pub search: String,
    pub selected_reciter: Option<Reciter>,
    pub selected_surah: u8,

    // playback
    pub play_state: PlayState,
    pub active: Option<ActiveTrack>,
    pub full: Option<FullRuntime>,
    pub retry_action: Option<RetryAction>,
    pub ayah_cache: HashMap<AyahKey, Arc<Vec<u8>>>,
    ayah_fetching: HashSet<AyahKey>,
    pub timings: HashMap<(String, u8), TimingsEntry>,
    timings_requested: HashSet<(String, u8)>,
    pub surah_texts: HashMap<u8, SurahTextEntry>,
    surah_text_requested: HashSet<u8>,
    pub selected_tafsir_ayah: Option<(u8, u16)>,
    pub selected_tafsir_book: String,
    pub ayah_tafsirs: HashMap<(u8, u16), AyahTafsirEntry>,
    ayah_tafsir_requested: HashSet<(u8, u16)>,
    gharib_preload_anchor: Option<(u8, u16)>,
    pub active_radio: Option<String>,
    pub quran_svg: QuranSvg,
    pub tajweed: crate::tajweed::TajweedManager,
    pending_full_start: Option<u16>,
    pending_pause: bool,
    play_seq: u64,
    full_seq: u64,
    pump_cancels: Vec<Arc<AtomicBool>>,

    // UI-only state
    pub settings_open: bool,
    pub settings_device_open: bool,
    pub repeat_popover: bool,
    pub queue_popover: bool,
    pub repeat_anchor: Option<egui::Rect>,
    pub queue_anchor: Option<egui::Rect>,
    pub repeat_popover_rect: Option<egui::Rect>,
    pub queue_popover_rect: Option<egui::Rect>,
    pub repeat_draft: RepeatDraft,
    pub scrub: Option<f32>,
    pub cache_used: u64,
    pub cache_note: Option<String>,
    last_cache_poll: Instant,
    last_catalog_poll: Instant,

    // --- navigation & library UI state ---
    pub tab: Tab,
    pub listen_sub: ListenSub,
    pub fav_sub: FavSub,
    pub shuffle: bool,
    #[allow(dead_code)]
    pub info_open: bool,
    pub selected_playlist: Option<u64>,
    pub new_playlist_name: String,
    pub rename_playlist: Option<u64>,
    pub rename_buf: String,
    pub add_to_playlist_key: Option<String>,
    pub add_to_playlist_new: String,
    pub sleep_timer_end: Option<Instant>,
    pub sleep_timer_label: Option<String>,
    pub bookmark_ms: Option<u64>,
    pub show_remaining: bool,
    #[allow(dead_code)]
    pub lyrics_open: bool,
    #[allow(dead_code)]
    pub cast_open: bool,
    pub toast: Option<(String, Instant)>,
    pub cat_filter: Option<String>,
    pub filter_downloaded: bool,
    pub filter_favorite: bool,
    pub filter_duration: u8,
    pub downloads_filter: u8,
    pub pending_search: String,
    pub search_debounce: Option<Instant>,
    pub auto_queue: Vec<TrackRef>,
    /// Sequential queue the current playback was started from.
    pub auto_queue_base: Vec<TrackRef>,
    pub auto_shuffle: bool,
    /// Track keys already played in the current shuffle session.
    session_played: HashSet<String>,
    /// Pending + active downloads (processed one at a time).
    download_queue: VecDeque<String>,
    pub download_in_flight: Option<String>,
    /// Listen › By Reciter step two: show the chosen reciter's surahs.
    pub reciter_detail: bool,
    #[allow(dead_code)]
    pub sleep_choice_open: bool,
    /// Category filter row: expanded ("المزيد") + one-shot reset of the
    /// horizontal scroll to the RTL start.
    pub filters_expanded: bool,
    pub filters_scroll_reset: bool,
    /// Timestamp of the latest tab / sub-tab / filter switch for the fade-slide.
    pub content_anim: Option<Instant>,
    pub filter_skeleton_until: Option<Instant>,
    /// Full-player open / close animation timestamps.
    // --- Mushaf full-page reader state ---
    pub reader_focus_mode: bool,
    pub player_expanded: bool,
    pub mushaf_page: u16,
    pub mushaf_theme: u8,
    pub mushaf_zoom: f32,
    pub mushaf_sync: bool,
    pub mushaf_bookmarks: Vec<u16>,
    pub tajweed_enabled: bool,
    // --- mushaf follow & history UI state ---
    pub mushaf_follow_mode: MushafFollowMode,
    pub mushaf_scroll_anim_from: f32,
    pub mushaf_scroll_anim_to: Option<f32>,
    pub mushaf_scroll_anim_start: Option<std::time::Instant>,
    pub mushaf_scroll_last_user: Option<std::time::Instant>,
    pub mushaf_last_tracked_ayah: Option<(u8, u16)>,
    pub history_reciter_filter: Option<String>,
    pub history_confirm_clear: bool,
    // --- session persistence ---
    pub session_scroll_offset: f32,
    pub pending_scroll_restore: Option<f32>,
    pub pending_session_prompt: Option<SessionState>,
    pending_session_restore: Option<SessionState>,
    last_session_save: Instant,
    last_saved_ayah: Option<(u8, u16)>,
    was_window_focused: bool,
    // --- media controls / taskbar (item 25) ---
    pub media_controls: crate::media_controls::MediaControls,
    // --- account / sync UI state (item 22) ---
    pub account_name_buf: String,
    pub account_email_buf: String,
    pub sync_status: Option<String>,
    // --- release updater (item 26) ---
    pub updater: crate::updater::Updater,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = cc.egui_ctx.clone();
        theme::install_fonts(&ctx);
        icons::init(&ctx);
        surah_names::init(&ctx);

        let settings = Settings::load();
        i18n::set_language(settings.language);
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(i18n::t("app.name").to_owned()));
        let dark = settings.effective_dark(&ctx);
        let mut theme = Theme::for_kind(if dark {
            ThemeKind::Dark
        } else {
            ThemeKind::Light
        });
        theme::apply_accent(&mut theme, settings.accent);
        if settings.high_contrast {
            theme::apply_high_contrast(&mut theme);
        }
        theme::apply_style(&ctx, &theme, settings.reduced_motion);
        theme::apply_zoom(&ctx, settings.font_scale);
        logo::init(&ctx);

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("quran-net")
            .enable_all()
            .build()
            .expect("failed to start the async runtime");
        let (events_tx, events_rx) = unbounded_channel();
        let quran_svg = QuranSvg::new(&ctx, rt.handle().clone(), settings.offline);
        let tajweed =
            crate::tajweed::TajweedManager::new(&ctx, rt.handle().clone(), settings.offline);

        let cache_root = crate::cache::storage_dir(settings.storage_location.is_some());
        let cache = DiskCache::new(
            cache_root,
            settings.disk_cache_enabled,
            settings.offline && settings.disk_cache_enabled,
            settings.cache_limit_bytes(),
        );
        let cache_used = cache.used_bytes();
        let mut player = AudioPlayer::new(
            settings.output_device.as_deref(),
            settings.effective_volume(),
        );
        player.set_speed(settings.playback_speed);
        let devices = output_devices();

        let mut app = Self {
            ctx,
            theme,
            api: ApiClient::new(),
            rt,
            events_tx,
            events_rx,
            player,
            cache,
            catalog_store: CatalogStore::new(catalog_cache_dir()),
            catalog_mem: CatalogMemoryCache::new(CATALOG_TTL),
            output_devices: devices,
            catalogs: [SourceCatalog::default(), SourceCatalog::default()],
            catalog_refreshing: [false, false],
            reciters: Vec::new(),
            filter: None,
            search: String::new(),
            selected_reciter: None,
            selected_surah: 1,
            play_state: PlayState::Stopped,
            active: None,
            full: None,
            retry_action: None,
            ayah_cache: HashMap::new(),
            ayah_fetching: HashSet::new(),
            timings: HashMap::new(),
            timings_requested: HashSet::new(),
            surah_texts: HashMap::new(),
            surah_text_requested: HashSet::new(),
            selected_tafsir_ayah: None,
            selected_tafsir_book: tafsir::MUKHTASAR_SLUG.to_owned(),
            ayah_tafsirs: HashMap::new(),
            ayah_tafsir_requested: HashSet::new(),
            gharib_preload_anchor: None,
            active_radio: None,
            quran_svg,
            tajweed,
            pending_full_start: None,
            pending_pause: false,
            play_seq: 0,
            full_seq: 0,
            pump_cancels: Vec::new(),
            settings_open: false,
            settings_device_open: false,
            repeat_popover: false,
            queue_popover: false,
            repeat_anchor: None,
            queue_anchor: None,
            repeat_popover_rect: None,
            queue_popover_rect: None,
            repeat_draft: RepeatDraft::default(),
            scrub: None,
            cache_used,
            cache_note: None,
            last_cache_poll: Instant::now(),
            last_catalog_poll: Instant::now(),
            tab: Tab::Listen,
            listen_sub: ListenSub::ByReciter,
            fav_sub: FavSub::Reciters,
            shuffle: false,
            info_open: false,
            selected_playlist: None,
            new_playlist_name: String::new(),
            rename_playlist: None,
            rename_buf: String::new(),
            add_to_playlist_key: None,
            add_to_playlist_new: String::new(),
            sleep_timer_end: None,
            sleep_timer_label: None,
            bookmark_ms: None,
            show_remaining: false,
            lyrics_open: false,
            cast_open: false,
            toast: None,
            cat_filter: None,
            filter_downloaded: false,
            filter_favorite: false,
            filter_duration: 0,
            downloads_filter: 0,
            pending_search: String::new(),
            search_debounce: None,
            auto_queue: Vec::new(),
            auto_queue_base: Vec::new(),
            auto_shuffle: false,
            session_played: HashSet::new(),
            download_queue: VecDeque::new(),
            download_in_flight: None,
            reciter_detail: false,
            sleep_choice_open: false,
            filters_expanded: false,
            filters_scroll_reset: true,
            content_anim: None,
            filter_skeleton_until: None,
            reader_focus_mode: false,
            player_expanded: false,
            mushaf_page: settings
                .mushaf_page
                .clamp(1, crate::quran_svg::TOTAL_MUSHAF_PAGES),
            mushaf_theme: settings.mushaf_theme.min(3),
            mushaf_zoom: settings.mushaf_zoom.clamp(0.7, 1.8),
            mushaf_sync: settings.mushaf_sync,
            mushaf_bookmarks: settings.mushaf_bookmarks.clone(),
            tajweed_enabled: settings.tajweed_enabled,
            mushaf_follow_mode: if settings.mushaf_sync {
                settings.mushaf_follow_mode
            } else {
                MushafFollowMode::Off
            },
            mushaf_scroll_anim_from: 0.0,
            mushaf_scroll_anim_to: None,
            mushaf_scroll_anim_start: None,
            mushaf_scroll_last_user: None,
            mushaf_last_tracked_ayah: None,
            history_reciter_filter: None,
            history_confirm_clear: false,
            session_scroll_offset: 0.0,
            pending_scroll_restore: None,
            pending_session_prompt: None,
            pending_session_restore: None,
            last_session_save: Instant::now(),
            last_saved_ayah: None,
            was_window_focused: true,
            media_controls: crate::media_controls::MediaControls::new(),
            account_name_buf: settings.account_name.clone().unwrap_or_default(),
            account_email_buf: settings.account_email.clone().unwrap_or_default(),
            sync_status: None,
            updater: crate::updater::Updater::new(),
            settings,
        };
        if let Some(session) = SessionState::load() {
            let now = unix_now();
            if session.is_expired(now) {
                app.pending_session_prompt = Some(session);
            } else {
                app.apply_session_state(session);
            }
        }
        // Warm the reader's current page and its immediate neighbors at startup
        // so opening المصحف is instant even with no network.
        app.quran_svg.prefetch_page(app.mushaf_page);
        app.recover_downloads();
        app.boot_catalog();
        app
    }

    // -----------------------------------------------------------------------
    // Event plumbing
    // -----------------------------------------------------------------------

    // -----------------------------------------------------------------------
    // Catalog
    // -----------------------------------------------------------------------

    fn boot_catalog(&mut self) {
        let now = unix_now();
        for source in Source::ALL {
            let idx = source_index(source);
            if let Some(record) = self.catalog_store.load(source) {
                let fresh = now.saturating_sub(record.saved_at) < CATALOG_TTL.as_millis() as u64;
                self.catalogs[idx].reciters = record.reciters;
                self.catalogs[idx].saved_at = Some(record.saved_at);
                self.catalogs[idx].status = if self.settings.offline {
                    SourceStatus::Offline {
                        saved_at: Some(record.saved_at),
                    }
                } else if fresh {
                    self.catalog_mem
                        .insert(source, self.catalogs[idx].reciters.clone());
                    SourceStatus::Live {
                        saved_at: record.saved_at,
                    }
                } else {
                    SourceStatus::Cached {
                        saved_at: record.saved_at,
                        reason: None,
                    }
                };
            }
        }
        self.rebuild_visible_reciters();
        self.select_initial_reciter();
        if !self.settings.offline {
            for source in Source::ALL {
                if !self.source_fresh(source) {
                    self.refresh_catalog(source);
                }
            }
        }
    }

    fn source_fresh(&self, source: Source) -> bool {
        let idx = source_index(source);
        let Some(saved_at) = self.catalogs[idx].saved_at else {
            return false;
        };
        matches!(self.catalogs[idx].status, SourceStatus::Live { .. })
            && unix_now().saturating_sub(saved_at) < CATALOG_TTL.as_millis() as u64
    }

    pub fn refresh_catalog(&mut self, source: Source) {
        let idx = source_index(source);
        if self.catalog_refreshing[idx] {
            return;
        }
        if self.settings.offline {
            let saved_at = self.catalogs[idx].saved_at;
            self.catalogs[idx].status = SourceStatus::Offline { saved_at };
            return;
        }
        self.catalog_refreshing[idx] = true;
        if self.catalogs[idx].reciters.is_empty() {
            self.catalogs[idx].status = SourceStatus::Loading;
        }
        let api = self.api.clone();
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api
                .fetch_source(source)
                .await
                .map_err(|error| error.user_message());
            let _ = tx.send(AppEvent::Catalog { source, result });
            ctx.request_repaint();
        });
    }

    fn handle_catalog_event(&mut self, source: Source, result: Result<Vec<Reciter>, String>) {
        let idx = source_index(source);
        self.catalog_refreshing[idx] = false;
        let had_data = !self.catalogs[idx].reciters.is_empty();
        let previous_saved_at = self.catalogs[idx].saved_at;
        match result {
            Ok(reciters) if !reciters.is_empty() => {
                let saved_at = unix_now();
                self.catalogs[idx].reciters = reciters.clone();
                self.catalogs[idx].saved_at = Some(saved_at);
                let _ = self.catalog_store.save(source, &reciters, saved_at);
                self.catalog_mem.insert(source, reciters);
                self.catalogs[idx].status = if self.settings.offline {
                    SourceStatus::Offline {
                        saved_at: Some(saved_at),
                    }
                } else {
                    SourceStatus::Live { saved_at }
                };
            }
            Ok(_) => {
                let message = i18n::t("error.empty_catalog").to_owned();
                self.mark_catalog_failure(idx, had_data, previous_saved_at, message);
            }
            Err(message) => {
                self.mark_catalog_failure(idx, had_data, previous_saved_at, message);
            }
        }
        self.rebuild_visible_reciters();
        self.ensure_selection();
    }

    fn mark_catalog_failure(
        &mut self,
        idx: usize,
        had_data: bool,
        saved_at: Option<u64>,
        error: String,
    ) {
        self.catalogs[idx].status = if self.settings.offline {
            SourceStatus::Offline { saved_at }
        } else if had_data {
            SourceStatus::Cached {
                saved_at: saved_at.unwrap_or(0),
                reason: Some(error),
            }
        } else {
            SourceStatus::Unavailable { error }
        };
    }

    pub fn rebuild_visible_reciters(&mut self) {
        let query = self.search.trim().to_lowercase();
        let mut list = Vec::new();
        for source in Source::ALL {
            if self.filter.is_some_and(|filter| filter != source) {
                continue;
            }
            let idx = source_index(source);
            for reciter in &self.catalogs[idx].reciters {
                if query.is_empty() || reciter.matches_query(&query) {
                    list.push(reciter.clone());
                }
            }
        }
        self.reciters = list;
    }

    fn select_initial_reciter(&mut self) {
        let last = self.settings.last_reciter.clone();
        if let Some(reciter) = last.and_then(|id| {
            self.reciters
                .iter()
                .find(|reciter| reciter.id == id)
                .cloned()
        }) {
            self.selected_reciter = Some(reciter);
            return;
        }
        if let Some(first) = self.reciters.first().cloned() {
            self.selected_reciter = Some(first);
        }
    }

    /// Keep the current selection if it still exists (refreshing its snapshot),
    /// otherwise fall back to the first visible reciter.
    fn ensure_selection(&mut self) {
        let current_id = self
            .selected_reciter
            .as_ref()
            .map(|reciter| reciter.id.clone());
        if let Some(id) = current_id {
            let found = self.find_reciter(&id);
            match found {
                Some(updated) => {
                    // Keep selection even when the current filter hides it.
                    self.selected_reciter = Some(updated);
                    return;
                }
                None => {
                    self.selected_reciter = None;
                }
            }
        }
        if let Some(first) = self.reciters.first().cloned() {
            self.selected_reciter = Some(first.clone());
            self.settings.last_reciter = Some(first.id);
            self.settings.save();
        }
    }

    fn find_reciter(&self, id: &str) -> Option<Reciter> {
        for catalog in &self.catalogs {
            if let Some(found) = catalog.reciters.iter().find(|reciter| reciter.id == id) {
                return Some(found.clone());
            }
        }
        None
    }

    #[allow(dead_code)]
    pub fn set_filter(&mut self, filter: Option<Source>) {
        if self.filter == filter {
            return;
        }
        self.filter = filter;
        self.rebuild_visible_reciters();
        if let Some(selected) = self.selected_reciter.clone() {
            if !self
                .reciters
                .iter()
                .any(|reciter| reciter.id == selected.id)
                && let Some(first) = self.reciters.first().cloned()
            {
                self.select_reciter(first);
            }
        } else if let Some(first) = self.reciters.first().cloned() {
            self.select_reciter(first);
        }
    }

    pub fn select_reciter(&mut self, reciter: Reciter) {
        if self
            .selected_reciter
            .as_ref()
            .is_some_and(|selected| selected.id == reciter.id)
        {
            return;
        }
        self.stop_playback();
        self.settings.last_reciter = Some(reciter.id.clone());
        self.settings.save();
        self.selected_reciter = Some(reciter);
        self.selected_surah = 1;
        if self.reciter_detail {
            self.pending_scroll_restore = Some(0.0);
        }
        self.settings_open = false;
        self.settings_device_open = false;
    }

    // -----------------------------------------------------------------------
    // Settings side effects
    // -----------------------------------------------------------------------

    pub fn apply_theme(&mut self) {
        let dark = self.settings.effective_dark(&self.ctx);
        self.settings.dark = dark;
        let mut theme = Theme::for_kind(if dark {
            ThemeKind::Dark
        } else {
            ThemeKind::Light
        });
        theme::apply_accent(&mut theme, self.settings.accent);
        if self.settings.high_contrast {
            theme::apply_high_contrast(&mut theme);
        }
        self.theme = theme;
        theme::apply_style(&self.ctx, &self.theme, self.settings.reduced_motion);
        theme::apply_zoom(&self.ctx, self.settings.font_scale);
    }

    pub fn toggle_theme(&mut self) {
        self.settings.theme_mode = if self.settings.dark {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        self.apply_theme();
        self.settings.save();
    }

    pub fn set_theme_mode(&mut self, mode: ThemeMode) {
        self.settings.theme_mode = mode;
        self.apply_theme();
        self.settings.save();
    }

    pub fn set_reduced_motion(&mut self, on: bool) {
        self.settings.reduced_motion = on;
        theme::apply_style(&self.ctx, &self.theme, on);
        self.settings.save();
    }

    pub fn set_zoom_level(&mut self, level: u8) {
        self.settings.font_scale = level;
        theme::apply_zoom(&self.ctx, level);
        self.settings.save();
    }

    /// Switch the UI locale live (no restart), persist it, and refresh the
    /// window title. Direction follows the resolved locale.
    pub fn set_language(&mut self, language: Language) {
        self.settings.language = language;
        i18n::set_language(language);
        self.ctx
            .send_viewport_cmd(egui::ViewportCommand::Title(i18n::t("app.name").to_owned()));
        self.settings.save();
        self.ctx.request_repaint();
    }

    pub fn set_visualizer_intensity(&mut self, intensity: f32) {
        self.settings.visualizer_intensity = intensity.clamp(0.2, 2.0);
        self.settings.save();
    }

    pub fn set_visualizer_glow(&mut self, on: bool) {
        self.settings.visualizer_glow = on;
        self.settings.save();
    }

    pub fn set_visualizer_ripple(&mut self, on: bool) {
        self.settings.visualizer_ripple = on;
        self.settings.save();
    }

    pub fn set_visualizer_links(&mut self, on: bool) {
        self.settings.visualizer_links = on;
        self.settings.save();
    }

    pub fn set_visualizer_style(&mut self, style: u8) {
        self.settings.visualizer_style = style.min(3);
        self.settings.save();
    }

    pub fn set_visualizer_shape(&mut self, shape: u8) {
        self.settings.visualizer_shape = shape.min(1);
        self.settings.save();
    }

    pub fn set_visualizer_density(&mut self, density: f32) {
        self.settings.visualizer_density = density.clamp(0.6, 1.6);
        self.settings.save();
    }

    pub fn set_visualizer_speed(&mut self, speed: f32) {
        self.settings.visualizer_speed = speed.clamp(0.3, 2.0);
        self.settings.save();
    }

    pub fn set_visualizer_vignette(&mut self, on: bool) {
        self.settings.visualizer_vignette = on;
        self.settings.save();
    }

    pub fn set_visualizer_beat_rings(&mut self, on: bool) {
        self.settings.visualizer_beat_rings = on;
        self.settings.save();
    }

    pub fn set_visualizer_parallax(&mut self, on: bool) {
        self.settings.visualizer_parallax = on;
        self.settings.save();
    }

    pub fn set_visualizer(&mut self, on: bool) {
        self.settings.visualizer_enabled = on;
        self.settings.save();
    }

    pub fn set_high_contrast(&mut self, on: bool) {
        self.settings.high_contrast = on;
        self.apply_theme();
        self.settings.save();
    }

    pub fn set_accent(&mut self, index: u8) {
        self.settings.accent = index;
        self.apply_theme();
        self.settings.save();
    }

    pub fn apply_volume(&mut self) {
        self.player.set_volume(self.settings.effective_volume());
        self.settings.save();
    }

    pub fn toggle_mute(&mut self) {
        self.settings.muted = !self.settings.muted;
        self.apply_volume();
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.settings.volume = volume.clamp(0.0, 1.0);
        if self.settings.volume > 0.0 {
            self.settings.muted = false;
        }
        self.player.set_volume(self.settings.effective_volume());
    }

    pub fn set_speed(&mut self, speed: f32) {
        let clamped = speed.clamp(0.5, 2.0);
        self.settings.playback_speed = clamped;
        self.player.set_speed(clamped);
        self.settings.save();
    }

    pub fn cycle_speed(&mut self) {
        const SPEEDS: [f32; 5] = [0.75, 1.0, 1.25, 1.5, 2.0];
        let current = self.settings.playback_speed;
        let next = SPEEDS
            .iter()
            .copied()
            .find(|&s| s > current + 0.01)
            .unwrap_or(SPEEDS[0]);
        self.set_speed(next);
    }

    #[allow(dead_code)]
    pub fn request_surah_text(&mut self, surah: u8) {
        if !(1..=114).contains(&surah) {
            return;
        }
        if matches!(
            self.surah_texts.get(&surah),
            Some(SurahTextEntry::Ready(_)) | Some(SurahTextEntry::Loading)
        ) {
            return;
        }
        if let Some(cached) = quran_text::load_cached(surah) {
            self.surah_texts
                .insert(surah, SurahTextEntry::Ready(cached));
            self.surah_text_requested.insert(surah);
            return;
        }
        if !self.surah_text_requested.insert(surah) {
            return;
        }
        self.surah_texts.insert(surah, SurahTextEntry::Loading);
        let api = self.api.clone();
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        let offline = self.settings.offline;
        self.rt.spawn(async move {
            let result = api
                .fetch_surah_text(surah, offline)
                .await
                .map_err(|e| e.user_message());
            let _ = tx.send(AppEvent::SurahText { surah, result });
            ctx.request_repaint();
        });
    }

    #[allow(dead_code)]
    pub fn ayah_text(&self, surah: u8, ayah: u16) -> Option<&str> {
        let SurahTextEntry::Ready(data) = self.surah_texts.get(&surah)? else {
            return None;
        };
        data.ayahs
            .iter()
            .find(|entry| entry.number == ayah)
            .map(|entry| entry.text.as_str())
    }

    /// Select an ayah on the visible Mushaf page (shows the ayah card without
    /// fetching tafsir until the user presses «التفسير»).
    pub fn select_ayah(&mut self, surah: u8, ayah: u16) {
        if !(1..=114).contains(&surah) || ayah == 0 {
            return;
        }
        self.selected_tafsir_ayah = Some((surah, ayah));
    }

    pub fn open_ayah_tafsir(&mut self, surah: u8, ayah: u16) {
        if !(1..=114).contains(&surah) || ayah == 0 {
            return;
        }
        self.selected_tafsir_ayah = Some((surah, ayah));
        self.request_ayah_tafsir(surah, ayah);
        // Prefetch neighboring ayahs silently so stepping next/prev is instant.
        let total = ayah_count(surah).unwrap_or(ayah);
        if ayah < total {
            self.request_ayah_tafsir(surah, ayah + 1);
        }
        if ayah > 1 {
            self.request_ayah_tafsir(surah, ayah - 1);
        }
    }

    pub fn set_tafsir_book(&mut self, slug: &str) {
        if self.selected_tafsir_book == slug {
            return;
        }
        self.selected_tafsir_book = slug.to_owned();
        self.ayah_tafsirs.clear();
        self.ayah_tafsir_requested.clear();
        if let Some((surah, ayah)) = self.selected_tafsir_ayah {
            self.request_ayah_tafsir(surah, ayah);
        }
    }

    /// Preload word meanings smoothly for the ayah slide viewer:
    /// * On a new surah or jump (> 3 ayahs away): preload 10 before and 10 after.
    /// * On every new sequential ayah: preload the next 5 ayahs.
    pub fn preload_ayah_meanings_window(&mut self, surah: u8, ayah: u16) {
        if !(1..=114).contains(&surah) || ayah == 0 {
            return;
        }
        let prev = self.gharib_preload_anchor;
        if prev == Some((surah, ayah)) {
            return;
        }
        self.gharib_preload_anchor = Some((surah, ayah));
        let total = ayah_count(surah).unwrap_or(ayah);
        let is_step = matches!(
            prev,
            Some((ps, pa)) if ps == surah && ayah.abs_diff(pa) <= 3
        );
        self.request_ayah_tafsir(surah, ayah);
        if is_step {
            let end = ayah.saturating_add(5).min(total);
            for a in (ayah.saturating_add(1))..=end {
                self.request_ayah_tafsir(surah, a);
            }
        } else {
            let start = ayah.saturating_sub(10).max(1);
            let end = ayah.saturating_add(10).min(total);
            for a in start..=end {
                if a != ayah {
                    self.request_ayah_tafsir(surah, a);
                }
            }
        }
    }

    pub fn request_ayah_tafsir(&mut self, surah: u8, ayah: u16) {
        let key = (surah, ayah);
        if matches!(
            self.ayah_tafsirs.get(&key),
            Some(AyahTafsirEntry::Ready(_)) | Some(AyahTafsirEntry::Loading)
        ) {
            return;
        }
        let book = self.selected_tafsir_book.clone();
        if let Some(cached) = tafsir::load_cached_ayah_book(surah, ayah, &book) {
            self.ayah_tafsirs
                .insert(key, AyahTafsirEntry::Ready(cached));
            self.ayah_tafsir_requested.insert(key);
            return;
        }
        if !self.ayah_tafsir_requested.insert(key) {
            return;
        }
        self.ayah_tafsirs.insert(key, AyahTafsirEntry::Loading);
        let api = self.api.clone();
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        let offline = self.settings.offline;
        self.rt.spawn(async move {
            let result = api
                .fetch_ayah_tafsir_book(surah, ayah, &book, offline)
                .await
                .map_err(|e| e.user_message());
            let _ = tx.send(AppEvent::AyahTafsir {
                surah,
                ayah,
                book,
                result,
            });
            ctx.request_repaint();
        });
    }

    pub fn retry_ayah_tafsir(&mut self, surah: u8, ayah: u16) {
        let key = (surah, ayah);
        self.ayah_tafsirs.remove(&key);
        self.ayah_tafsir_requested.remove(&key);
        self.request_ayah_tafsir(surah, ayah);
    }

    #[allow(dead_code)]
    pub fn surah_text_loading(&self, surah: u8) -> bool {
        matches!(self.surah_texts.get(&surah), Some(SurahTextEntry::Loading))
    }

    pub fn set_disk_cache_enabled(&mut self, enabled: bool) {
        self.settings.disk_cache_enabled = enabled;
        self.cache.set_enabled(enabled);
        if !enabled {
            self.settings.offline = false;
            self.cache.set_offline(false);
        }
        self.cache_note = None;
        self.refresh_cache_status();
        self.sync_offline_statuses();
        self.settings.save();
    }

    pub fn set_cache_limit_mb(&mut self, limit_mb: u64) {
        self.settings.cache_limit_mb = limit_mb.clamp(64, 16_384);
        self.cache.set_max_bytes(self.settings.cache_limit_bytes());
        self.cache_used = self.cache.used_bytes();
        self.settings.save();
    }

    pub fn set_offline(&mut self, offline: bool) {
        if offline && !self.settings.disk_cache_enabled {
            self.settings.disk_cache_enabled = true;
            self.cache.set_enabled(true);
        }
        self.settings.offline = offline;
        self.cache.set_offline(offline);
        self.quran_svg.set_offline(offline);
        self.tajweed.set_offline(offline);
        self.cache_note = None;
        self.sync_offline_statuses();
        if !offline {
            for source in Source::ALL {
                if !self.source_fresh(source)
                    && self.catalogs[source_index(source)].reciters.is_empty()
                {
                    self.refresh_catalog(source);
                }
            }
        }
        self.settings.save();
    }

    /// Toggle a specific recitation between favorites and regular list by its unique ID.
    pub fn toggle_reciter_favorite(&mut self, reciter_id: &str) {
        let id = reciter_id.to_owned();
        if self.settings.reciter_favorites.contains(&id) {
            self.settings.reciter_favorites.retain(|n| *n != id);
            self.push_toast(i18n::t("toast.reciter_fav_removed"));
        } else {
            self.settings.reciter_favorites.push(id);
            self.push_toast(i18n::t("toast.reciter_fav_added"));
        }
        self.settings.save();
    }

    pub fn push_toast(&mut self, message: impl Into<String>) {
        self.toast = Some((message.into(), Instant::now()));
    }

    pub fn toast_text(&self) -> Option<&str> {
        let (text, at) = self.toast.as_ref()?;
        (at.elapsed() < Duration::from_millis(2400)).then_some(text.as_str())
    }

    // -----------------------------------------------------------------------
    // Library: favorites, history, playlists, downloads, timer, search
    // -----------------------------------------------------------------------

    pub fn reciter_by_id(&self, id: &str) -> Option<Reciter> {
        self.catalogs
            .iter()
            .flat_map(|catalog| catalog.reciters.iter())
            .find(|reciter| reciter.id == id)
            .cloned()
    }

    pub fn is_reciter_favorite(&self, reciter: &Reciter) -> bool {
        self.settings.reciter_favorites.contains(&reciter.id)
    }

    pub fn is_favorite_surah(&self, reciter_id: &str, surah: u8) -> bool {
        self.settings
            .favorite_surahs
            .iter()
            .any(|fav| fav.reciter_id == reciter_id && fav.surah == surah)
    }

    pub fn toggle_favorite_surah(&mut self, reciter: &Reciter, surah: u8) {
        if let Some(pos) = self
            .settings
            .favorite_surahs
            .iter()
            .position(|fav| fav.reciter_id == reciter.id && fav.surah == surah)
        {
            self.settings.favorite_surahs.remove(pos);
            self.push_toast(i18n::t("toast.surah_fav_removed"));
        } else {
            self.settings.favorite_surahs.push(FavoriteSurah {
                reciter_id: reciter.id.clone(),
                surah,
            });
            self.push_toast(i18n::t("toast.surah_fav_added"));
        }
        self.settings.save();
    }

    pub fn toggle_favorite_reciter(&mut self, reciter: &Reciter) {
        self.toggle_reciter_favorite(&reciter.id);
    }

    pub fn record_history(&mut self, reciter: &Reciter, surah: u8) {
        let now = unix_now();
        self.session_played
            .insert(format!("{}:{}", reciter.id, surah));
        let name = reciter.display_name();
        self.settings
            .history
            .retain(|h| !(h.reciter_id == reciter.id && h.surah == surah));
        self.settings.history.insert(
            0,
            HistoryEntry {
                reciter_id: reciter.id.clone(),
                reciter_name: name,
                surah,
                played_at: now,
                ayah: self
                    .active
                    .as_ref()
                    .filter(|a| a.reciter.id == reciter.id && a.surah == surah)
                    .map(|a| a.queue.current())
                    .unwrap_or(1),
                duration_ms: self.track_duration_ms(&reciter.id, surah),
                position_ms: self
                    .active
                    .as_ref()
                    .filter(|a| a.reciter.id == reciter.id && a.surah == surah)
                    .map(|_| self.current_position_ms())
                    .unwrap_or(0),
            },
        );
        self.settings.history.truncate(1000);
        self.settings.save();
    }

    pub fn resume_history_entry(&mut self, entry: &HistoryEntry) {
        let Some(reciter) = self.reciter_by_id(&entry.reciter_id) else {
            self.push_toast(i18n::t("toast.reciter_unavailable"));
            return;
        };
        if !reciter.supports_surah(entry.surah) {
            self.push_toast(i18n::t("toast.surah_unavailable"));
            return;
        }
        self.selected_reciter = Some(reciter.clone());
        self.selected_surah = entry.surah;
        self.begin_surah_playback(entry.surah, (entry.ayah > 1).then_some(entry.ayah));
        if reciter.mode() == PlaybackMode::FullSurah && entry.position_ms > 0 {
            self.start_full_playback(&reciter, entry.surah, entry.position_ms, None, false);
        }
    }

    /// Toggle Mushaf recitation sync directly between Off and AutoScroll.
    pub fn toggle_mushaf_sync(&mut self) {
        self.mushaf_follow_mode = if self.mushaf_follow_mode.is_active() {
            MushafFollowMode::Off
        } else {
            MushafFollowMode::AutoScroll
        };
        self.mushaf_sync = self.mushaf_follow_mode.is_active();
        self.mushaf_scroll_last_user = None;
        self.mushaf_last_tracked_ayah = None;
        self.mushaf_scroll_anim_to = None;
        self.mushaf_scroll_anim_start = None;
        self.settings.mushaf_follow_mode = self.mushaf_follow_mode;
        self.settings.mushaf_sync = self.mushaf_sync;
        self.settings.save();
    }

    /// Cycle Mushaf tracking mode: Off -> AutoScroll (A) -> CameraFollow (B) -> Off.
    #[allow(dead_code)]
    pub fn cycle_mushaf_follow_mode(&mut self) {
        self.mushaf_follow_mode = self.mushaf_follow_mode.cycle();
        self.mushaf_sync = self.mushaf_follow_mode.is_active();
        self.mushaf_scroll_last_user = None;
        self.mushaf_last_tracked_ayah = None;
        self.mushaf_scroll_anim_to = None;
        self.mushaf_scroll_anim_start = None;
        self.settings.mushaf_follow_mode = self.mushaf_follow_mode;
        self.settings.mushaf_sync = self.mushaf_sync;
        self.settings.save();
    }

    pub fn clear_history(&mut self) {
        self.settings.history.clear();
        self.settings.save();
        self.push_toast(i18n::t("toast.history_cleared"));
    }

    pub fn remove_history_at(&mut self, index: usize) {
        if index < self.settings.history.len() {
            self.settings.history.remove(index);
            self.settings.save();
        }
    }

    /// Recently played unique surah/reciter pairs (newest first).
    pub fn recently_played(&self, max: usize) -> Vec<HistoryEntry> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for entry in &self.settings.history {
            let key = format!("{}:{}", entry.reciter_id, entry.surah);
            if seen.insert(key) {
                out.push(entry.clone());
                if out.len() >= max {
                    break;
                }
            }
        }
        out
    }

    pub fn create_playlist(&mut self, name: &str) -> Option<u64> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }
        let id = self.settings.next_id.max(1);
        self.settings.next_id = id + 1;
        self.settings.playlists.push(Playlist {
            id,
            name: trimmed.to_owned(),
            tracks: Vec::new(),
        });
        self.settings.save();
        self.push_toast(i18n::t("toast.playlist_created"));
        Some(id)
    }

    pub fn delete_playlist(&mut self, id: u64) {
        self.settings.playlists.retain(|p| p.id != id);
        if self.selected_playlist == Some(id) {
            self.selected_playlist = None;
        }
        self.settings.save();
        self.push_toast(i18n::t("toast.playlist_deleted"));
    }

    pub fn rename_playlist(&mut self, id: u64, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(playlist) = self.settings.playlists.iter_mut().find(|p| p.id == id) {
            playlist.name = trimmed.to_owned();
            self.settings.save();
        }
    }

    /// Add a track to a playlist. Returns false when it already exists.
    pub fn add_to_playlist(&mut self, id: u64, reciter_id: &str, surah: u8) -> bool {
        let Some(playlist) = self.settings.playlists.iter_mut().find(|p| p.id == id) else {
            return false;
        };
        if playlist
            .tracks
            .iter()
            .any(|t| t.reciter_id == reciter_id && t.surah == surah)
        {
            self.push_toast(i18n::t("toast.playlist_exists"));
            return false;
        }
        playlist.tracks.push(TrackRef {
            reciter_id: reciter_id.to_owned(),
            surah,
        });
        self.settings.save();
        self.push_toast(i18n::t("toast.playlist_added"));
        true
    }

    pub fn remove_from_playlist(&mut self, id: u64, index: usize) {
        if let Some(playlist) = self.settings.playlists.iter_mut().find(|p| p.id == id)
            && index < playlist.tracks.len()
        {
            playlist.tracks.remove(index);
            self.settings.save();
        }
    }

    pub fn move_playlist_track(&mut self, id: u64, index: usize, delta: i32) {
        if let Some(playlist) = self.settings.playlists.iter_mut().find(|p| p.id == id) {
            let len = playlist.tracks.len();
            if len < 2 || index >= len {
                return;
            }
            let target = index as i32 + delta;
            if target < 0 || target >= len as i32 {
                return;
            }
            playlist.tracks.swap(index, target as usize);
            self.settings.save();
        }
    }

    pub fn track_duration_ms(&self, reciter_id: &str, surah: u8) -> u64 {
        if let Some(ms) = self.surah_duration_ms(reciter_id, surah) {
            return ms;
        }
        if let Some(entry) = self
            .settings
            .downloads
            .iter()
            .find(|d| d.reciter_id == reciter_id && d.surah == surah && d.duration_ms > 0)
        {
            return entry.duration_ms;
        }
        u64::from(ayah_count(surah).unwrap_or(0)) * 5_000
    }

    pub fn playlist_total_ms(&self, playlist: &Playlist) -> u64 {
        playlist
            .tracks
            .iter()
            .map(|track| self.track_duration_ms(&track.reciter_id, track.surah))
            .sum()
    }

    /// Play a surah with a specific reciter. The upcoming queue is the
    /// reciter's following surahs (shuffled when shuffle is enabled).
    pub fn play_track(&mut self, reciter_id: &str, surah: u8) {
        let base = self
            .reciter_by_id(reciter_id)
            .filter(|reciter| reciter.supports_surah(surah))
            .map(|reciter| sequential_queue_after(&reciter, surah))
            .unwrap_or_default();
        self.auto_queue_base = base.clone();
        if self.shuffle {
            self.auto_queue = self.shuffled_same_reciter_queue(reciter_id, surah, &base);
            self.auto_shuffle = true;
        } else {
            self.auto_queue = base;
            self.auto_shuffle = false;
        }
        self.play_track_prepared(reciter_id, surah);
    }

    /// Like [`Self::play_track`] but with an explicit upcoming queue.
    pub fn play_track_with_queue(&mut self, reciter_id: &str, surah: u8, queue: Vec<TrackRef>) {
        self.auto_queue_base = queue.clone();
        if self.shuffle {
            self.auto_queue = self.shuffled_same_reciter_queue(reciter_id, surah, &queue);
            self.auto_shuffle = true;
        } else {
            self.auto_queue = queue;
            self.auto_shuffle = false;
        }
        self.play_track_prepared(reciter_id, surah);
    }

    fn play_track_prepared(&mut self, reciter_id: &str, surah: u8) {
        let Some(reciter) = self.reciter_by_id(reciter_id) else {
            self.push_toast(i18n::t("toast.reciter_unavailable"));
            return;
        };
        if !reciter.supports_surah(surah) {
            self.push_toast(i18n::t("toast.surah_unavailable"));
            return;
        }
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.reciter.id != reciter.id)
        {
            self.session_played.clear();
        }
        self.selected_reciter = Some(reciter);
        self.selected_surah = surah;
        self.selected_tafsir_ayah = None;
        let page = self.quran_svg.surah_start_page(surah);
        self.mushaf_page = page;
        self.quran_svg.prefetch_page(page);
        self.tab = Tab::Mushaf;
        self.settings_open = false;
        self.content_anim = Some(Instant::now());
        self.begin_surah_playback(surah, None);
    }

    /// Play a list of tracks sequentially or shuffled.
    pub fn play_collection(&mut self, tracks: Vec<TrackRef>, shuffle: bool) {
        let mut tracks = tracks;
        if tracks.is_empty() {
            return;
        }
        let first = tracks.remove(0);
        self.session_played.clear();
        self.auto_queue_base = tracks.clone();
        self.shuffle = shuffle;
        self.auto_shuffle = shuffle;
        if shuffle {
            // Shuffle keeps the upcoming queue on the same reciter as the
            // current track; the playlist's tracks for that reciter come first.
            let mut same: Vec<TrackRef> = tracks
                .iter()
                .filter(|track| track.reciter_id == first.reciter_id)
                .cloned()
                .collect();
            if same.is_empty() {
                self.auto_queue =
                    self.shuffled_same_reciter_queue(&first.reciter_id, first.surah, &tracks);
            } else {
                shuffle_tracks(&mut same);
                self.auto_queue = same;
            }
        } else {
            self.auto_queue = tracks;
        }
        self.play_track_prepared(&first.reciter_id, first.surah);
    }

    /// Shuffle the selected reciter's entire catalog.
    pub fn shuffle_reciter_catalog(&mut self) {
        let Some(reciter) = self.selected_reciter.clone() else {
            self.push_toast(i18n::t("toast.select_reciter_first"));
            return;
        };
        let mut queue: Vec<TrackRef> = reciter
            .surahs
            .iter()
            .map(|&surah| TrackRef {
                reciter_id: reciter.id.clone(),
                surah,
            })
            .collect();
        if queue.is_empty() {
            return;
        }
        self.session_played.clear();
        shuffle_tracks(&mut queue);
        let first = queue.remove(0);
        self.auto_queue_base = sequential_queue_after(&reciter, first.surah);
        self.auto_queue = queue;
        self.auto_shuffle = true;
        self.shuffle = true;
        self.play_track_prepared(&first.reciter_id, first.surah);
    }

    /// Shuffle / unshuffle the upcoming queue from the mini and full players.
    pub fn set_shuffle(&mut self, on: bool) {
        self.shuffle = on;
        self.auto_shuffle = on;
        if let Some(active) = self.active.clone() {
            let (reciter_id, surah) = (active.reciter.id.clone(), active.surah);
            if on {
                let base = sequential_queue_after(&active.reciter, surah);
                self.auto_queue = self.shuffled_same_reciter_queue(&reciter_id, surah, &base);
            } else {
                // Restore the sequential queue (catalog / playlist), skipping
                // tracks already played in this shuffle session.
                let base = if self.auto_queue_base.is_empty() {
                    sequential_queue_after(&active.reciter, surah)
                } else {
                    self.auto_queue_base.clone()
                };
                let filtered: Vec<TrackRef> = base
                    .into_iter()
                    .filter(|track| {
                        !self
                            .session_played
                            .contains(&format!("{}:{}", track.reciter_id, track.surah))
                    })
                    .collect();
                if filtered.is_empty() {
                    self.auto_queue = sequential_queue_after(&active.reciter, surah);
                } else {
                    self.auto_queue = filtered;
                }
            }
        }
        self.push_toast(if on {
            i18n::t("toast.shuffle_on")
        } else {
            i18n::t("toast.shuffle_off")
        });
    }

    /// Upcoming tracks for shuffle mode: only the current reciter, shuffling
    /// the unplayed surahs and excluding the current one.
    fn shuffled_same_reciter_queue(
        &self,
        reciter_id: &str,
        current_surah: u8,
        fallback: &[TrackRef],
    ) -> Vec<TrackRef> {
        let Some(reciter) = self.reciter_by_id(reciter_id) else {
            return fallback.to_vec();
        };
        let mut queue: Vec<TrackRef> = reciter
            .surahs
            .iter()
            .copied()
            .filter(|&surah| {
                surah != current_surah
                    && !self
                        .session_played
                        .contains(&format!("{}:{}", reciter.id, surah))
            })
            .map(|surah| TrackRef {
                reciter_id: reciter.id.clone(),
                surah,
            })
            .collect();
        if queue.is_empty() {
            queue = reciter
                .surahs
                .iter()
                .copied()
                .filter(|&surah| surah != current_surah)
                .map(|surah| TrackRef {
                    reciter_id: reciter.id.clone(),
                    surah,
                })
                .collect();
        }
        if queue.is_empty() {
            return fallback.to_vec();
        }
        shuffle_tracks(&mut queue);
        queue
    }

    /// Move a queued track to another position (queue popover drag-reorder).
    pub fn move_queue_track(&mut self, from: usize, to: usize) {
        if from >= self.auto_queue.len() || to >= self.auto_queue.len() || from == to {
            return;
        }
        let track = self.auto_queue.remove(from);
        self.auto_queue.insert(to, track);
    }

    /// Play a single ayah in another reciter/riwayah as a quick preview without
    /// changing the active reciter, queue, or saved listening settings.
    pub fn preview_ayah_in_reciter(&mut self, reciter: Reciter, surah: u8, ayah: u16) {
        let disk_key = ayah_cache_key(&reciter.id, surah, ayah);
        let query = AudioQuery::ayah(&reciter, surah, ayah);
        let url = match resolve_audio_url(&reciter, &query) {
            Ok(url) => url,
            Err(error) => {
                self.push_toast(error.user_message());
                return;
            }
        };
        let label = format!(
            "{} · {}",
            reciter.display_name(),
            reciter.riwayah.clone().unwrap_or_default()
        );
        self.push_toast(i18n::t("toast.preview_loading"));
        let api = self.api.clone();
        let cache = self.cache.clone();
        let offline = self.settings.offline;
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = async {
                if cache.enabled()
                    && let Some(bytes) = cache.get_ayah(&disk_key).await
                {
                    return Ok::<Vec<u8>, String>(bytes);
                }
                if offline {
                    return Err(i18n::t("toast.preview_offline").to_owned());
                }
                let bytes = api
                    .fetch_ayah_audio(&url)
                    .await
                    .map_err(|e| e.user_message())?;
                if cache.enabled() {
                    cache.put_ayah(&disk_key, bytes.clone()).await;
                }
                Ok(bytes)
            }
            .await;
            match result {
                Ok(bytes) => {
                    let _ = tx.send(AppEvent::PreviewAyahReady { bytes, label });
                }
                Err(message) => {
                    let _ = tx.send(AppEvent::PreviewAyahFailed { message });
                }
            }
            ctx.request_repaint();
        });
    }

    /// Append a track to the end of the upcoming queue.
    pub fn add_to_queue(&mut self, reciter_id: &str, surah: u8) {
        let track = TrackRef {
            reciter_id: reciter_id.to_owned(),
            surah,
        };
        self.auto_queue.push(track.clone());
        self.auto_queue_base.push(track);
        self.push_toast(i18n::t("toast.added_to_queue"));
    }

    /// Insert a track right at the front so it plays immediately after the current one.
    pub fn play_next(&mut self, reciter_id: &str, surah: u8) {
        let track = TrackRef {
            reciter_id: reciter_id.to_owned(),
            surah,
        };
        self.auto_queue.insert(0, track.clone());
        self.auto_queue_base.insert(0, track);
        self.push_toast(i18n::t("toast.added_play_next"));
    }

    /// Remove one upcoming track from the queue.
    pub fn remove_queue_track(&mut self, index: usize) {
        if index < self.auto_queue.len() {
            self.auto_queue.remove(index);
        }
    }

    /// Clear all upcoming tracks from the queue.
    pub fn clear_queue(&mut self) {
        self.auto_queue.clear();
        self.auto_queue_base.clear();
    }

    /// Jump to an item in the upcoming queue (from the queue popover). The
    /// remaining items keep their current order as the new queue.
    pub fn play_from_queue(&mut self, index: usize) {
        if index >= self.auto_queue.len() {
            return;
        }
        let track = self.auto_queue.remove(index);
        self.auto_queue_base = self.auto_queue.clone();
        self.auto_shuffle = self.shuffle;
        self.play_track_prepared(&track.reciter_id, track.surah);
    }

    /// Pick the next track from the auto-play queue when a surah finishes.
    fn try_auto_next(&mut self) -> bool {
        if !self.settings.auto_play_next {
            return false;
        }
        loop {
            if self.auto_queue.is_empty() {
                return false;
            }
            let next = self.auto_queue.remove(0);
            if let Some(reciter) = self.reciter_by_id(&next.reciter_id)
                && reciter.supports_surah(next.surah)
            {
                self.selected_reciter = Some(reciter);
                self.selected_surah = next.surah;
                // Follow the queue in المصحف only when the reader opted into
                // recitation sync; otherwise leave the visible/remembered page alone.
                if self.mushaf_sync {
                    let page = self.quran_svg.surah_start_page(next.surah);
                    self.mushaf_page = page;
                    self.selected_tafsir_ayah = None;
                    self.quran_svg.prefetch_page(page);
                }
                self.begin_surah_playback(next.surah, None);
                return true;
            }
        }
    }

    #[allow(dead_code)]
    pub fn download_key(reciter_id: &str, surah: u8) -> String {
        format!("{reciter_id}:{surah}")
    }

    pub fn download_entry(&self, reciter_id: &str, surah: u8) -> Option<&DownloadEntry> {
        self.settings
            .downloads
            .iter()
            .find(|d| d.reciter_id == reciter_id && d.surah == surah)
    }

    pub fn start_download(&mut self, reciter_id: &str, surah: u8) {
        self.start_download_inner(reciter_id, surah, false);
    }

    /// Queue a contiguous range of surahs (e.g. 1..=114 or 78..=114) for offline listening.
    pub fn download_reciter_range(
        &mut self,
        reciter_id: &str,
        start_surah: u8,
        end_surah: u8,
    ) -> usize {
        if self.settings.offline {
            self.push_toast(i18n::t("toast.offline_disable_first"));
            return 0;
        }
        if self.settings.wifi_only && crate::net::wifi_connected() == Some(false) {
            self.push_toast(i18n::t("toast.wifi_only"));
            return 0;
        }
        let Some(base_reciter) = self.reciter_by_id(reciter_id) else {
            return 0;
        };
        if !self.settings.disk_cache_enabled {
            self.settings.disk_cache_enabled = true;
            self.cache.set_enabled(true);
        }
        let (lo, hi) = if start_surah <= end_surah {
            (start_surah.max(1), end_surah.min(114))
        } else {
            (end_surah.max(1), start_surah.min(114))
        };
        let mut added = 0usize;
        for surah in lo..=hi {
            if !base_reciter.supports_surah(surah) {
                continue;
            }
            let key = format!("{reciter_id}:{surah}");
            let skip = self.settings.downloads.iter().any(|d| {
                d.key == key
                    && matches!(
                        d.status,
                        DownloadStatus::Completed
                            | DownloadStatus::InProgress
                            | DownloadStatus::Queued
                    )
            });
            if skip {
                continue;
            }
            let surah_name = surah_meta(surah)
                .map(|meta| crate::ui::arabic::clean(meta.arabic))
                .unwrap_or_else(|| i18n::t_args("common.surah_n", &[("n", &num(surah))]));
            let duration_ms = self.track_duration_ms(reciter_id, surah);
            let entry = DownloadEntry {
                reciter_id: reciter_id.to_owned(),
                reciter_name: base_reciter.display_name(),
                surah,
                surah_name,
                size_bytes: 0,
                duration_ms,
                status: DownloadStatus::Queued,
                progress: 0,
                created_at: unix_now(),
                key: key.clone(),
                error: None,
            };
            if let Some(existing) = self.settings.downloads.iter_mut().find(|d| d.key == key) {
                *existing = entry;
            } else {
                self.settings.downloads.insert(0, entry);
            }
            if !self.download_queue.contains(&key) {
                self.download_queue.push_back(key);
            }
            added += 1;
        }
        if added > 0 {
            self.settings.save();
            self.pump_download_queue();
            self.push_toast(format!("تم إضافة {added} سورة إلى قائمة التحميل"));
        } else {
            self.push_toast("كل السور في هذا النطاق محمّلة بالفعل أو قيد التحميل");
        }
        added
    }

    /// Retry a failed download or re-download a completed one.
    pub fn retry_download(&mut self, key: &str) {
        let Some((reciter_id, surah, status)) = self
            .settings
            .downloads
            .iter()
            .find(|d| d.key == key)
            .map(|d| (d.reciter_id.clone(), d.surah, d.status))
        else {
            return;
        };
        if matches!(status, DownloadStatus::InProgress | DownloadStatus::Queued) {
            return;
        }
        self.start_download_inner(&reciter_id, surah, true);
    }

    fn start_download_inner(&mut self, reciter_id: &str, surah: u8, force: bool) {
        if self.settings.offline {
            self.push_toast(i18n::t("toast.offline_disable_first"));
            return;
        }
        if self.settings.wifi_only && crate::net::wifi_connected() == Some(false) {
            self.push_toast(i18n::t("toast.wifi_only"));
            return;
        }
        let Some(base_reciter) = self.reciter_by_id(reciter_id) else {
            return;
        };
        if !base_reciter.supports_surah(surah) {
            return;
        }
        let key = format!("{reciter_id}:{surah}");
        if let Some(existing) = self.settings.downloads.iter().find(|d| d.key == key) {
            match existing.status {
                DownloadStatus::Completed if !force => return,
                DownloadStatus::InProgress | DownloadStatus::Queued => return,
                _ => {}
            }
        }
        if !self.settings.disk_cache_enabled {
            self.settings.disk_cache_enabled = true;
            self.cache.set_enabled(true);
        }
        let surah_name = surah_meta(surah)
            .map(|meta| crate::ui::arabic::clean(meta.arabic))
            .unwrap_or_else(|| i18n::t_args("common.surah_n", &[("n", &num(surah))]));
        let duration_ms = self.track_duration_ms(reciter_id, surah);
        let entry = DownloadEntry {
            reciter_id: reciter_id.to_owned(),
            reciter_name: base_reciter.display_name(),
            surah,
            surah_name,
            size_bytes: 0,
            duration_ms,
            status: DownloadStatus::Queued,
            progress: 0,
            created_at: unix_now(),
            key: key.clone(),
            error: None,
        };
        if let Some(existing) = self.settings.downloads.iter_mut().find(|d| d.key == key) {
            *existing = entry;
        } else {
            self.settings.downloads.insert(0, entry);
        }
        self.settings.save();
        if !self.download_queue.contains(&key) {
            self.download_queue.push_back(key);
        }
        self.pump_download_queue();
    }

    /// Pick a same-recitation EveryAyah bitrate variant matching the quality
    /// preference ("موفّرة" ≈ 64 kbps, "عالية" ≈ 192 kbps) when the catalog
    /// offers one. The cache key stays tied to the original reciter id.
    fn download_reciter_for_quality(&self, reciter: &Reciter) -> Reciter {
        let quality = self.settings.download_quality.min(2);
        if quality == 1 {
            return reciter.clone();
        }
        let AudioLocator::AyahFiles {
            base_url,
            subfolder,
        } = &reciter.locator
        else {
            return reciter.clone();
        };
        let target: i64 = if quality == 0 { 64 } else { 192 };
        let base_name = subfolder_base(subfolder);
        let mut best: Option<(i64, String)> = None;
        for other in &self.reciters {
            if other.source != reciter.source || other.name != reciter.name {
                continue;
            }
            let AudioLocator::AyahFiles {
                base_url: other_base,
                subfolder: other_sub,
            } = &other.locator
            else {
                continue;
            };
            if other_base != base_url
                || other_sub == subfolder
                || subfolder_base(other_sub) != base_name
            {
                continue;
            }
            let Some(kbps) = subfolder_kbps(other_sub) else {
                continue;
            };
            let distance = (kbps as i64 - target).abs();
            if best.as_ref().is_none_or(|(d, _)| distance < *d) {
                best = Some((distance, other_sub.clone()));
            }
        }
        if let Some((_, sub)) = best {
            let mut out = reciter.clone();
            out.locator = AudioLocator::AyahFiles {
                base_url: base_url.clone(),
                subfolder: sub,
            };
            out
        } else {
            reciter.clone()
        }
    }

    /// True when every audio file of a completed download exists on disk.
    /// Works even before the reciter catalog has finished loading at startup.
    fn download_files_present(&self, reciter_id: &str, surah: u8) -> bool {
        if let Some(reciter) = self.reciter_by_id(reciter_id) {
            return match reciter.mode() {
                PlaybackMode::FullSurah => self.cache.has_full_surah(reciter_id, surah),
                PlaybackMode::AyahByAyah => {
                    let count = ayah_count(surah).unwrap_or(0);
                    count > 0
                        && (1..=count).all(|ayah| {
                            self.cache.has_key(&ayah_cache_key(reciter_id, surah, ayah))
                        })
                }
            };
        }
        // Catalog not loaded yet: check disk cache directly for either mode.
        if self.cache.has_full_surah(reciter_id, surah) {
            return true;
        }
        let count = ayah_count(surah).unwrap_or(0);
        count > 0
            && (1..=count).all(|ayah| self.cache.has_key(&ayah_cache_key(reciter_id, surah, ayah)))
    }

    /// Reconcile persisted download entries with the cache after startup or a
    /// storage move: interrupted downloads become retryable failures and
    /// completed entries whose files vanished are flagged.
    fn recover_downloads(&mut self) {
        let mut changed = false;
        for index in 0..self.settings.downloads.len() {
            let (reciter_id, surah, status) = {
                let entry = &self.settings.downloads[index];
                (entry.reciter_id.clone(), entry.surah, entry.status)
            };
            match status {
                DownloadStatus::InProgress | DownloadStatus::Queued => {
                    let entry = &mut self.settings.downloads[index];
                    entry.status = DownloadStatus::Failed;
                    entry.progress = 0;
                    entry.error = Some(i18n::t("error.download.stopped_on_close").to_owned());
                    changed = true;
                }
                DownloadStatus::Completed => {
                    // Never wipe a completed download if the catalog isn't loaded yet.
                    if self.reciter_by_id(&reciter_id).is_some()
                        && !self.download_files_present(&reciter_id, surah)
                    {
                        let entry = &mut self.settings.downloads[index];
                        entry.status = DownloadStatus::Failed;
                        entry.progress = 0;
                        entry.error = Some(i18n::t("error.download.missing_file").to_owned());
                        changed = true;
                    }
                }
                DownloadStatus::Failed => {
                    // Auto-heal entries that were previously falsely flagged while files stayed on disk.
                    if self.download_files_present(&reciter_id, surah) {
                        let entry = &mut self.settings.downloads[index];
                        entry.status = DownloadStatus::Completed;
                        entry.progress = 100;
                        entry.error = None;
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.settings.save();
        }
        self.sync_download_protection();
    }

    /// Keep saved-download files pinned so LRU cache eviction never removes them.
    fn sync_download_protection(&self) {
        let mut keys: Vec<String> = Vec::new();
        for entry in &self.settings.downloads {
            if entry.status != DownloadStatus::Completed {
                continue;
            }
            let Some(reciter) = self.reciter_by_id(&entry.reciter_id) else {
                // Keep both possible key layouts pinned even before catalog loads.
                keys.push(full_surah_cache_key(&entry.reciter_id, entry.surah));
                continue;
            };
            match reciter.mode() {
                PlaybackMode::FullSurah => {
                    keys.push(full_surah_cache_key(&entry.reciter_id, entry.surah));
                }
                PlaybackMode::AyahByAyah => {
                    let count = ayah_count(entry.surah).unwrap_or(0);
                    for ayah in 1..=count {
                        keys.push(ayah_cache_key(&entry.reciter_id, entry.surah, ayah));
                    }
                }
            }
        }
        self.cache.set_protected(keys);
    }

    fn fail_download_entry(&mut self, key: &str, reason: String) {
        if let Some(entry) = self.settings.downloads.iter_mut().find(|d| d.key == key) {
            entry.status = DownloadStatus::Failed;
            entry.progress = 0;
            entry.error = Some(reason);
        }
        if self.download_in_flight.as_deref() == Some(key) {
            self.download_in_flight = None;
        }
        self.settings.save();
    }

    /// Start the next queued download when none is active.
    fn pump_download_queue(&mut self) {
        if self.download_in_flight.is_some() {
            return;
        }
        while let Some(key) = self.download_queue.pop_front() {
            let Some((reciter_id, surah, status)) = self
                .settings
                .downloads
                .iter()
                .find(|d| d.key == key)
                .map(|d| (d.reciter_id.clone(), d.surah, d.status))
            else {
                continue;
            };
            if status != DownloadStatus::Queued {
                continue;
            }
            let Some(base) = self.reciter_by_id(&reciter_id) else {
                self.fail_download_entry(&key, i18n::t("error.reciter_not_in_catalog").to_owned());
                continue;
            };
            let reciter = self.download_reciter_for_quality(&base);
            self.install_download(&key, &reciter, surah);
            break;
        }
    }

    fn install_download(&mut self, key: &str, reciter: &Reciter, surah: u8) {
        self.download_in_flight = Some(key.to_owned());
        let client = crate::api::build_download_http_client();
        let cache = self.cache.clone();
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        let reciter = reciter.clone();
        let key = key.to_owned();
        let bitrate_kbps = reciter
            .bitrate
            .as_deref()
            .and_then(|b| {
                b.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse::<u64>()
                    .ok()
            })
            .unwrap_or(128)
            .max(1);
        self.rt.spawn(async move {
            let _ = tx.send(AppEvent::DownloadProgress {
                key: key.clone(),
                progress: 2,
            });
            let result = run_download(&client, &cache, &tx, &ctx, &key, &reciter, surah).await;
            let (size, duration, error) = match result {
                Ok(size) => {
                    // bitrate is kbit/s → duration(ms) = bytes * 8 / kbit
                    let duration = size.saturating_mul(8) / bitrate_kbps;
                    (size, duration, None)
                }
                Err(error) => (0, 0, Some(error)),
            };
            let _ = tx.send(AppEvent::DownloadDone {
                key,
                size_bytes: size,
                duration_ms: duration,
                error,
            });
            ctx.request_repaint();
        });
    }

    fn delete_download_files(&self, reciter_id: &str, surah: u8) {
        let mode = self.reciter_by_id(reciter_id).map(|reciter| reciter.mode());
        if !matches!(mode, Some(PlaybackMode::AyahByAyah)) {
            self.cache
                .remove_key(&full_surah_cache_key(reciter_id, surah));
        }
        if !matches!(mode, Some(PlaybackMode::FullSurah)) {
            let count = ayah_count(surah).unwrap_or(0);
            for ayah in 1..=count {
                self.cache
                    .remove_key(&ayah_cache_key(reciter_id, surah, ayah));
            }
        }
    }

    pub fn remove_download(&mut self, key: &str) {
        let Some(entry) = self
            .settings
            .downloads
            .iter()
            .find(|d| d.key == key)
            .cloned()
        else {
            return;
        };
        self.settings.downloads.retain(|d| d.key != key);
        self.download_queue.retain(|queued| queued != key);
        self.delete_download_files(&entry.reciter_id, entry.surah);
        self.settings.save();
        self.sync_download_protection();
        self.refresh_cache_status();
    }

    pub fn clear_downloads_completed(&mut self) {
        let removed: Vec<DownloadEntry> = self
            .settings
            .downloads
            .iter()
            .filter(|d| d.status == DownloadStatus::Completed)
            .cloned()
            .collect();
        for entry in &removed {
            self.delete_download_files(&entry.reciter_id, entry.surah);
        }
        self.settings
            .downloads
            .retain(|d| d.status != DownloadStatus::Completed);
        self.settings.save();
        self.sync_download_protection();
        self.refresh_cache_status();
    }
}
impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.tick();
        // Best-effort session flush on window unfocus/minimize or close request.
        // AudioPlayer stays alive across minimize/unfocus.
        let (focused, close_requested) = ctx.input(|i| (i.focused, i.viewport().close_requested()));
        if close_requested || (self.was_window_focused && !focused) {
            self.persist_session_async();
        }
        self.was_window_focused = focused;
        if self.settings.mushaf_theme != self.mushaf_theme
            || (self.settings.mushaf_zoom - self.mushaf_zoom).abs() > 0.001
            || self.settings.mushaf_sync != self.mushaf_sync
            || self.settings.mushaf_follow_mode != self.mushaf_follow_mode
            || self.settings.mushaf_bookmarks != self.mushaf_bookmarks
            || self.settings.tajweed_enabled != self.tajweed_enabled
            || (self.mushaf_page >= 1 && self.settings.mushaf_page != self.mushaf_page)
        {
            self.settings.mushaf_theme = self.mushaf_theme;
            self.settings.mushaf_zoom = self.mushaf_zoom;
            self.settings.mushaf_sync = self.mushaf_sync;
            self.settings.mushaf_follow_mode = self.mushaf_follow_mode;
            self.settings.mushaf_bookmarks = self.mushaf_bookmarks.clone();
            self.settings.tajweed_enabled = self.tajweed_enabled;
            self.settings.mushaf_page = self
                .mushaf_page
                .clamp(1, crate::quran_svg::TOTAL_MUSHAF_PAGES);
            self.settings.save();
        }
        // Adaptive repaint cadence: smooth visuals when active, low CPU/GPU while reading or idle.
        let viz_settling =
            self.settings.visualizer_enabled && self.player.visualizer_snapshot(false).rms > 0.008;
        if self.play_state.is_playing() {
            let ms = if !self.settings.visualizer_enabled || self.settings.reduced_motion {
                140
            } else if self.player_expanded {
                34
            } else if self.tab == Tab::Mushaf {
                75
            } else {
                110
            };
            ctx.request_repaint_after(Duration::from_millis(ms));
        } else if self.play_state.is_loading()
            || self.repeat_popover
            || self.queue_popover
            || self.toast.is_some()
            || self.sleep_timer_end.is_some()
            || viz_settling
        {
            ctx.request_repaint_after(Duration::from_millis(120));
        } else if self.catalog_refreshing.iter().any(|flag| *flag) || self.updater.is_checking() {
            ctx.request_repaint_after(Duration::from_millis(350));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_shortcuts(&ctx);
        let focus = self.reader_focus_mode && self.tab == Tab::Mushaf;
        let expand_anim_id = egui::Id::unique("player-expand-anim");
        let raw_expand = if focus || self.settings.reduced_motion {
            if !focus && self.player_expanded {
                1.0
            } else {
                0.0
            }
        } else {
            ctx.animate_bool_with_time(expand_anim_id, self.player_expanded, 0.30)
        };
        // Smooth cubic ease-in-out curve for natural sheet expand/collapse.
        let expand_t = if raw_expand < 0.5 {
            4.0 * raw_expand * raw_expand * raw_expand
        } else {
            1.0 - (-2.0 * raw_expand + 2.0).powi(3) / 2.0
        };
        if !focus && expand_t > 0.001 && expand_t < 0.999 {
            ctx.request_repaint();
        }

        if !focus {
            titlebar::show(self, ui);
            nav::show(self, ui);
            player_bar::show(self, ui);
        }
        let body_rect = ui.available_rect_before_wrap();
        if !focus && expand_t >= 0.999 {
            tabs::show_expanded_player(self, ui);
        } else {
            tabs::show(self, ui);
            if !focus && expand_t > 0.001 {
                tabs::show_expanded_player_animated(self, &ctx, body_rect, expand_t);
            }
        }

        self.show_popovers(&ctx);
        settings::show(self, &ctx);
        tabs::show_overlays(self, &ctx);
        self.close_popovers_on_click(&ctx);
    }
}

// ---------------------------------------------------------------------------
// Download pipeline helpers
// ---------------------------------------------------------------------------

/// "Alafasy_128kbps" → ("Alafasy", 128); "Ali_64kbps" → 64.
fn subfolder_base(subfolder: &str) -> &str {
    match subfolder.rfind('_') {
        Some(idx) if subfolder_kbps(&subfolder[idx + 1..]).is_some() => &subfolder[..idx],
        _ => subfolder,
    }
}

/// Reciter catalog surahs following `surah`, in catalog order.
fn sequential_queue_after(reciter: &Reciter, surah: u8) -> Vec<TrackRef> {
    reciter
        .surahs
        .iter()
        .copied()
        .filter(|&item| item > surah)
        .map(|item| TrackRef {
            reciter_id: reciter.id.clone(),
            surah: item,
        })
        .collect()
}

/// In-place Fisher–Yates shuffle seeded from the clock.
fn shuffle_tracks(queue: &mut [TrackRef]) {
    if queue.len() < 2 {
        return;
    }
    let mut seed = unix_now() as usize;
    for i in (1..queue.len()).rev() {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let j = (seed >> 33) % (i + 1);
        queue.swap(i, j);
    }
}

fn subfolder_kbps(text: &str) -> Option<u32> {
    let lower = text.to_ascii_lowercase();
    let trimmed = lower
        .strip_suffix("kbps")
        .or_else(|| lower.strip_suffix('k'))
        .unwrap_or(&lower);
    if trimmed.len() == lower.len() {
        return None;
    }
    trimmed.parse::<u32>().ok()
}

async fn download_get_with_retry(
    client: &reqwest::Client,
    url: &str,
) -> Result<reqwest::Response, String> {
    let mut last = i18n::t("error.connect").to_owned();
    for attempt in 0..3u32 {
        match client.get(url).send().await {
            Ok(response) if response.status().is_success() => return Ok(response),
            Ok(response) => {
                let status = response.status().as_u16();
                last = i18n::t_args("error.http_status", &[("status", &num(status))]);
                let retryable = status == 408 || status == 425 || status == 429 || status >= 500;
                if !retryable {
                    return Err(last);
                }
            }
            Err(error) => {
                last = if error.is_timeout() {
                    i18n::t("error.timeout").to_owned()
                } else if error.is_connect() {
                    i18n::t("error.connect").to_owned()
                } else {
                    i18n::t("error.disconnected").to_owned()
                };
            }
        }
        if attempt < 2 {
            tokio::time::sleep(Duration::from_millis(600 * (1u64 << attempt))).await;
        }
    }
    Err(last)
}

/// Stream one audio URL into `part`, reporting progress within
/// `base_progress..=base_progress + span`.
#[allow(clippy::too_many_arguments)]
async fn stream_to_file(
    client: &reqwest::Client,
    url: &str,
    part: &std::path::Path,
    base_progress: u8,
    span: u8,
    key: &str,
    tx: &UnboundedSender<AppEvent>,
    ctx: &Context,
) -> Result<u64, String> {
    use tokio::io::AsyncWriteExt as _;
    let mut response = download_get_with_retry(client, url).await?;
    if let Some(parent) = part.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| i18n::t_args("error.create_dir", &[("error", &error.to_string())]))?;
    }
    let mut file = tokio::fs::File::create(part)
        .await
        .map_err(|error| i18n::t_args("error.create_file", &[("error", &error.to_string())]))?;
    let total = response.content_length();
    let mut received: u64 = 0;
    let mut last_pct: u8 = base_progress;
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                file.write_all(&chunk).await.map_err(|error| {
                    i18n::t_args("error.save_file", &[("error", &error.to_string())])
                })?;
                received += chunk.len() as u64;
                let pct = match total {
                    Some(total) if total > 0 => {
                        let frac = (received as f64 / total as f64).clamp(0.0, 1.0) as f32;
                        base_progress.saturating_add((span as f32 * frac) as u8)
                    }
                    _ => base_progress,
                };
                if pct > last_pct {
                    last_pct = pct;
                    let _ = tx.send(AppEvent::DownloadProgress {
                        key: key.to_owned(),
                        progress: pct,
                    });
                    ctx.request_repaint();
                }
            }
            Ok(None) => break,
            Err(error) => {
                let _ = file.flush().await;
                drop(file);
                return Err(if error.is_timeout() {
                    i18n::t("error.timeout_download").to_owned()
                } else {
                    i18n::t("error.disconnected_download").to_owned()
                });
            }
        }
    }
    file.flush()
        .await
        .map_err(|error| i18n::t_args("error.save_file", &[("error", &error.to_string())]))?;
    drop(file);
    if received == 0 {
        return Err(i18n::t("error.empty_file").to_owned());
    }
    if let Some(total) = total
        && received < total
    {
        return Err(i18n::t("error.incomplete_transfer").to_owned());
    }
    Ok(received)
}

async fn run_download(
    client: &reqwest::Client,
    cache: &DiskCache,
    tx: &UnboundedSender<AppEvent>,
    ctx: &Context,
    key: &str,
    reciter: &Reciter,
    surah: u8,
) -> Result<u64, String> {
    match reciter.mode() {
        PlaybackMode::FullSurah => {
            let query = AudioQuery::full_surah(reciter, surah);
            let url = resolve_audio_url(reciter, &query).map_err(|e| e.user_message())?;
            let cache_key = full_surah_cache_key(&reciter.id, surah);
            let part = cache
                .part_path(&cache_key, unix_now())
                .ok_or_else(|| i18n::t("error.storage_disabled").to_owned())?;
            match stream_to_file(client, &url, &part, 2, 93, key, tx, ctx).await {
                Ok(_) => {
                    let _ = tx.send(AppEvent::DownloadProgress {
                        key: key.to_owned(),
                        progress: 97,
                    });
                    ctx.request_repaint();
                    cache.finish_download(&cache_key, &part).inspect_err(|_| {
                        let _ = std::fs::remove_file(&part);
                    })
                }
                Err(error) => {
                    let _ = tokio::fs::remove_file(&part).await;
                    Err(error)
                }
            }
        }
        PlaybackMode::AyahByAyah => {
            let count =
                ayah_count(surah).ok_or_else(|| i18n::t("error.invalid_surah").to_owned())?;
            let mut total: u64 = 0;
            for ayah in 1..=count {
                let query = AudioQuery::ayah(reciter, surah, ayah);
                let url = resolve_audio_url(reciter, &query).map_err(|e| e.user_message())?;
                let cache_key = ayah_cache_key(&reciter.id, surah, ayah);
                if let Some(path) = cache.cached_path(&cache_key) {
                    // Resume/resume-like behaviour: keep ayahs already saved.
                    total += std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
                } else {
                    let part = cache
                        .part_path(&cache_key, unix_now())
                        .ok_or_else(|| i18n::t("error.storage_disabled").to_owned())?;
                    let done_before = ((ayah as u32 - 1) * 96) / count as u32;
                    let base = (2 + done_before).min(99) as u8;
                    let span = ((96 / count as u32).max(1)) as u8;
                    match stream_to_file(client, &url, &part, base, span, key, tx, ctx).await {
                        Ok(_) => {
                            let size = cache.finish_download(&cache_key, &part).inspect_err(|_| {
                                let _ = std::fs::remove_file(&part);
                            });
                            match size {
                                Ok(size) => total += size,
                                Err(error) => {
                                    let _ = std::fs::remove_file(&part);
                                    return Err(i18n::t_args(
                                        "error.ayah_numbered",
                                        &[("ayah", &num(ayah)), ("error", &error.to_string())],
                                    ));
                                }
                            }
                        }
                        Err(error) => {
                            let _ = tokio::fs::remove_file(&part).await;
                            return Err(i18n::t_args(
                                "error.ayah_numbered",
                                &[("ayah", &num(ayah)), ("error", &error.to_string())],
                            ));
                        }
                    }
                }
                let pct = (2 + ((ayah as u32 * 96) / count as u32)).min(99) as u8;
                let _ = tx.send(AppEvent::DownloadProgress {
                    key: key.to_owned(),
                    progress: pct,
                });
                ctx.request_repaint();
            }
            Ok(total)
        }
    }
}

#[cfg(test)]
mod session_tests {
    use super::*;

    #[test]
    fn session_state_round_trip() {
        let state = SessionState {
            surah_id: 2,
            ayah_number: 50,
            audio_position_ms: 123_456,
            reciter_id: Some("mp3quran:mishary".to_owned()),
            speed: 1.25,
            tab_index: Tab::Mushaf.index(),
            scroll_offset: 320.5,
            timestamp: 1_700_000_000,
        };
        let json = serde_json::to_string(&state).expect("serialize");
        let parsed: SessionState = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed.sanitized(), state);
    }

    #[test]
    fn session_state_sanitizes_invalid_surah_and_corrupt_fields() {
        let bad = SessionState {
            surah_id: 250,
            ayah_number: 999,
            audio_position_ms: 42_000,
            reciter_id: None,
            speed: f32::NAN,
            tab_index: 99,
            scroll_offset: -10.0,
            timestamp: 100,
        };
        let clean = bad.sanitized();
        assert_eq!(clean.surah_id, 1);
        assert_eq!(clean.ayah_number, 1);
        assert_eq!(clean.audio_position_ms, 0);
        assert_eq!(clean.speed, 1.0);
        assert_eq!(clean.tab_index, 5);
        assert_eq!(clean.scroll_offset, 0.0);
    }

    #[test]
    fn session_state_expiry_check() {
        let now = 10_000_000;
        let fresh = SessionState {
            surah_id: 1,
            ayah_number: 1,
            audio_position_ms: 0,
            reciter_id: None,
            speed: 1.0,
            tab_index: 0,
            scroll_offset: 0.0,
            timestamp: now - SESSION_MAX_AGE_SECS + 10,
        };
        let expired = SessionState {
            timestamp: now - SESSION_MAX_AGE_SECS - 10,
            ..fresh.clone()
        };
        assert!(!fresh.is_expired(now));
        assert!(expired.is_expired(now));
        assert!(serde_json::from_str::<SessionState>("{not valid").is_err());
    }
}

include!("session.rs");
include!("types.rs");
include!("settings.rs");
include!("methods_extra.rs");
