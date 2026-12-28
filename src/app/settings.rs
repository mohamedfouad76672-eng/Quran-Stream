fn default_schema_version() -> u32 {
    SETTINGS_SCHEMA_VERSION
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub dark: bool,
    pub reduced_motion: bool,
    pub disk_cache_enabled: bool,
    pub cache_limit_mb: u64,
    pub offline: bool,
    pub volume: f32,
    pub muted: bool,
    pub playback_speed: f32,
    pub output_device: Option<String>,
    pub sidebar_collapsed: bool,
    pub last_reciter: Option<String>,
    /// Reciters marked as favorites by the user.
    pub reciter_favorites: Vec<String>,
    // --- appearance ---
    pub theme_mode: ThemeMode,
    pub accent: u8,
    pub font_scale: u8,
    #[serde(default = "default_meaning_font_size")]
    pub meaning_font_size: f32,
    #[serde(default = "default_asbab_font_size")]
    pub asbab_font_size: f32,
    #[serde(default = "default_asbab_line_gap")]
    pub asbab_line_gap: f32,
    pub high_contrast: bool,
    pub visualizer_enabled: bool,
    #[serde(default = "default_viz_intensity")]
    pub visualizer_intensity: f32,
    #[serde(default = "default_true")]
    pub visualizer_glow: bool,
    #[serde(default = "default_true")]
    pub visualizer_ripple: bool,
    #[serde(default = "default_true")]
    pub visualizer_links: bool,
    #[serde(default)]
    pub visualizer_style: u8,
    #[serde(default)]
    pub visualizer_shape: u8,
    #[serde(default = "default_viz_unit")]
    pub visualizer_density: f32,
    #[serde(default = "default_viz_unit")]
    pub visualizer_speed: f32,
    #[serde(default = "default_true")]
    pub visualizer_vignette: bool,
    #[serde(default = "default_true")]
    pub visualizer_beat_rings: bool,
    #[serde(default = "default_true")]
    pub visualizer_parallax: bool,
    // --- audio ---
    pub gapless: bool,
    pub auto_play_next: bool,
    pub crossfade_ms: u32,
    // --- downloads ---
    pub wifi_only: bool,
    pub download_quality: u8,
    pub storage_location: Option<String>,
    // --- notifications / timer ---
    pub notifications_playback: bool,
    pub sleep_timer_default: u16,
    // --- language (direction follows the resolved locale) ---
    pub language: Language,
    // --- library ---
    pub favorite_surahs: Vec<FavoriteSurah>,
    pub playlists: Vec<Playlist>,
    pub history: Vec<HistoryEntry>,
    pub downloads: Vec<DownloadEntry>,
    pub next_id: u64,
    pub recent_searches: Vec<String>,
    // --- mushaf reader persistence ---
    #[serde(default)]
    pub mushaf_page: u16,
    #[serde(default)]
    pub mushaf_theme: u8,
    #[serde(default = "default_mushaf_zoom")]
    pub mushaf_zoom: f32,
    #[serde(default = "default_true")]
    pub mushaf_sync: bool,
    #[serde(default)]
    pub mushaf_follow_mode: MushafFollowMode,
    #[serde(default)]
    pub mushaf_bookmarks: Vec<u16>,
    #[serde(default)]
    pub tajweed_enabled: bool,
    // --- account / sync ---
    #[serde(default)]
    pub account_name: Option<String>,
    #[serde(default)]
    pub account_email: Option<String>,
    #[serde(default)]
    pub sync_file_path: Option<String>,
    #[serde(default)]
    pub last_sync_at: Option<u64>,
    // --- updates ---
    #[serde(default)]
    pub update_repo: Option<String>,
}

fn default_mushaf_zoom() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

fn default_meaning_font_size() -> f32 {
    15.0
}

fn default_asbab_font_size() -> f32 {
    14.5
}

fn default_asbab_line_gap() -> f32 {
    7.0
}

fn default_viz_intensity() -> f32 {
    1.0
}

fn default_viz_unit() -> f32 {
    1.0
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            dark: true,
            reduced_motion: false,
            disk_cache_enabled: false,
            cache_limit_mb: 500,
            offline: false,
            volume: 0.8,
            muted: false,
            playback_speed: 1.0,
            output_device: None,
            sidebar_collapsed: false,
            last_reciter: None,
            reciter_favorites: Vec::new(),
            theme_mode: ThemeMode::Dark,
            accent: 0,
            font_scale: 1,
            meaning_font_size: 15.0,
            asbab_font_size: 14.5,
            asbab_line_gap: 7.0,
            high_contrast: false,
            visualizer_enabled: true,
            visualizer_intensity: 1.0,
            visualizer_glow: true,
            visualizer_ripple: true,
            visualizer_links: true,
            visualizer_style: 1,
            visualizer_shape: 0,
            visualizer_density: 1.0,
            visualizer_speed: 1.0,
            visualizer_vignette: true,
            visualizer_beat_rings: true,
            visualizer_parallax: true,
            gapless: true,
            auto_play_next: true,
            crossfade_ms: 0,
            wifi_only: false,
            download_quality: 1,
            storage_location: None,
            notifications_playback: true,
            sleep_timer_default: 30,
            language: Language::System,
            favorite_surahs: Vec::new(),
            playlists: Vec::new(),
            history: Vec::new(),
            downloads: Vec::new(),
            next_id: 1,
            recent_searches: Vec::new(),
            mushaf_page: 1,
            mushaf_theme: 0,
            mushaf_zoom: 1.0,
            mushaf_sync: true,
            mushaf_follow_mode: MushafFollowMode::AutoScroll,
            mushaf_bookmarks: Vec::new(),
            tajweed_enabled: false,
            account_name: None,
            account_email: None,
            sync_file_path: None,
            last_sync_at: None,
            update_repo: None,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        let path = settings_path();
        let Ok(data) = std::fs::read(&path) else {
            return Self::default();
        };
        let raw_version = serde_json::from_slice::<serde_json::Value>(&data)
            .ok()
            .and_then(|v| v.get("schema_version").and_then(|n| n.as_u64()))
            .unwrap_or(1) as u32;
        if raw_version < SETTINGS_SCHEMA_VERSION {
            let backup = path.with_file_name(format!("settings.v{raw_version}.bak.json"));
            if !backup.exists() {
                let _ = std::fs::write(&backup, &data);
            }
        }
        match serde_json::from_slice::<Self>(&data) {
            Ok(mut settings) => {
                settings.schema_version = SETTINGS_SCHEMA_VERSION;
                settings.volume = settings.volume.clamp(0.0, 1.0);
                settings.playback_speed = settings.playback_speed.clamp(0.5, 2.0);
                // Offline mode only makes sense with the disk cache enabled.
                if !settings.disk_cache_enabled {
                    settings.offline = false;
                }
                settings.cache_limit_mb = settings.cache_limit_mb.clamp(64, 16_384);
                settings.visualizer_intensity = settings.visualizer_intensity.clamp(0.2, 2.0);
                settings.visualizer_style = settings.visualizer_style.min(3);
                settings.visualizer_shape = settings.visualizer_shape.min(1);
                settings.visualizer_density = settings.visualizer_density.clamp(0.6, 1.6);
                settings.visualizer_speed = settings.visualizer_speed.clamp(0.3, 2.0);
                settings
            }
            Err(error) => {
                log::warn!("settings file could not be parsed, using defaults: {error}");
                Self::default()
            }
        }
    }

    pub fn save(&self) {
        let path = settings_path();
        let Some(parent) = path.parent() else {
            return;
        };
        if let Err(error) = std::fs::create_dir_all(parent) {
            log::warn!("could not create settings directory: {error}");
            return;
        }
        let Ok(bytes) = serde_json::to_vec_pretty(self) else {
            return;
        };
        let tmp = path.with_extension("json.tmp");
        if let Err(error) = std::fs::write(&tmp, &bytes) {
            log::warn!("could not write settings: {error}");
            return;
        }
        if std::fs::rename(&tmp, &path).is_err() {
            // Windows may reject renaming over an existing file; remove only as a fallback.
            let _ = std::fs::remove_file(&path);
            if let Err(error) = std::fs::rename(&tmp, &path) {
                log::warn!("could not replace settings file: {error}");
            }
        }
    }

    pub fn cache_limit_bytes(&self) -> u64 {
        self.cache_limit_mb.saturating_mul(1024 * 1024)
    }

    pub fn effective_volume(&self) -> f32 {
        if self.muted { 0.0 } else { self.volume }
    }

    pub fn effective_dark(&self, ctx: &Context) -> bool {
        match self.theme_mode {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => ctx
                .system_theme()
                .map(|theme| theme == egui::Theme::Dark)
                .unwrap_or(true),
        }
    }
}

// ---------------------------------------------------------------------------
// Catalog state
// ---------------------------------------------------------------------------

