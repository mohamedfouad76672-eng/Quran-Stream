#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListenSub {
    ByReciter,
    BySurah,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FavSub {
    Reciters,
    Surahs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Language {
    /// Follow the operating-system UI locale (Arabic → `ar`, otherwise `en`).
    #[default]
    System,
    Arabic,
    English,
}

impl Language {
    /// Concrete locale for this choice (`System` resolves via the OS).
    pub fn resolved(self) -> Self {
        match self {
            Self::System => crate::ui::i18n::system_language(),
            other => other,
        }
    }

    /// Reading direction is locale-driven: Arabic → RTL, English → LTR.
    #[allow(dead_code)]
    pub fn is_rtl(self) -> bool {
        matches!(self.resolved(), Self::Arabic)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DownloadStatus {
    Queued,
    #[default]
    InProgress,
    Completed,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FavoriteSurah {
    pub reciter_id: String,
    pub surah: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrackRef {
    pub reciter_id: String,
    pub surah: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Playlist {
    pub id: u64,
    pub name: String,
    pub tracks: Vec<TrackRef>,
}

/// Mushaf automatic recitation tracking mode (persisted).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MushafFollowMode {
    Off,
    /// Mode A: smooth-scroll on ayah change (380ms ease-out); pauses on manual scroll.
    #[default]
    AutoScroll,
    /// Mode B: continuously lock active ayah to viewport center; snaps back within 1s.
    CameraFollow,
}

impl MushafFollowMode {
    pub const fn cycle(self) -> Self {
        match self {
            Self::Off => Self::AutoScroll,
            Self::AutoScroll => Self::CameraFollow,
            Self::CameraFollow => Self::Off,
        }
    }

    pub const fn is_active(self) -> bool {
        !matches!(self, Self::Off)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub reciter_id: String,
    pub reciter_name: String,
    pub surah: u8,
    pub played_at: u64,
    #[serde(default)]
    pub ayah: u16,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub position_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DownloadEntry {
    pub reciter_id: String,
    pub reciter_name: String,
    pub surah: u8,
    pub surah_name: String,
    pub size_bytes: u64,
    pub duration_ms: u64,
    pub status: DownloadStatus,
    pub progress: u8,
    pub created_at: u64,
    pub key: String,
    /// Reason shown in the UI when a download fails.
    #[serde(default)]
    pub error: Option<String>,
}

impl DownloadEntry {
    pub fn track_key(&self) -> String {
        format!("{}:{}", self.reciter_id, self.surah)
    }
}

pub const SETTINGS_SCHEMA_VERSION: u32 = 2;


#[allow(dead_code)]
#[derive(Clone, Debug)]
pub enum SourceStatus {
    Loading,
    Live {
        saved_at: u64,
    },
    /// Snapshot on disk. `reason` is set when a live refresh just failed.
    Cached {
        saved_at: u64,
        reason: Option<String>,
    },
    Offline {
        saved_at: Option<u64>,
    },
    Unavailable {
        error: String,
    },
}

#[allow(dead_code)]
impl SourceStatus {
    pub fn short_label(&self, refreshing: bool) -> &'static str {
        match self {
            Self::Loading => i18n::t("status.loading"),
            Self::Live { .. } if refreshing => i18n::t("status.refreshing"),
            Self::Live { .. } => i18n::t("status.live"),
            Self::Cached { .. } if refreshing => i18n::t("status.refreshing"),
            Self::Cached { .. } => i18n::t("status.cached"),
            Self::Offline { saved_at: Some(_) } => i18n::t("status.offline"),
            Self::Offline { saved_at: None } => i18n::t("status.offline"),
            Self::Unavailable { .. } => i18n::t("status.unavailable"),
        }
    }

    /// Detail shown in tooltips and the settings sheet.
    pub fn detail(&self, source: Source, refreshing: bool) -> String {
        let _ = source;
        match self {
            Self::Loading => i18n::t("status.detail.loading").to_owned(),
            Self::Live { saved_at } => {
                i18n::t_args("status.detail.live", &[("age", &relative_age(*saved_at))])
            }
            Self::Cached { saved_at, reason } => {
                let age = relative_age(*saved_at);
                let key = match reason {
                    Some(_) if !refreshing => "status.detail.cached_failed",
                    Some(_) => "status.detail.cached_retrying",
                    None => "status.detail.cached_refreshing",
                };
                i18n::t_args(key, &[("age", &age)])
            }
            Self::Offline {
                saved_at: Some(saved_at),
            } => i18n::t_args(
                "status.detail.offline_saved",
                &[("age", &relative_age(*saved_at))],
            ),
            Self::Offline { saved_at: None } => i18n::t("status.detail.offline_none").to_owned(),
            Self::Unavailable { error } => {
                i18n::t_args("status.detail.unavailable", &[("error", error)])
            }
        }
    }
}

#[derive(Clone)]
pub struct SourceCatalog {
    pub reciters: Vec<Reciter>,
    pub saved_at: Option<u64>,
    pub status: SourceStatus,
}

impl Default for SourceCatalog {
    fn default() -> Self {
        Self {
            reciters: Vec::new(),
            saved_at: None,
            status: SourceStatus::Loading,
        }
    }
}

/// Localized display label for a stable category key produced by
/// [`App::categories`].
pub fn category_label(category: &str) -> String {
    if let Some(key) = category.strip_prefix("style:") {
        return style_label(key).to_owned();
    }
    if let Some(riwayah) = category.strip_prefix("riwayah:") {
        return riwayah.to_owned();
    }
    if let Some(mode) = category.strip_prefix("mode:") {
        return match mode {
            "full_surah" => i18n::t("mode.full_surah").to_owned(),
            _ => i18n::t("mode.ayah_by_ayah").to_owned(),
        };
    }
    match category {
        "coverage:complete" => i18n::t("category.complete").to_owned(),
        "coverage:partial" => i18n::t("category.partial").to_owned(),
        other => other.to_owned(),
    }
}

pub fn source_index(source: Source) -> usize {
    match source {
        Source::Mp3Quran => 0,
        Source::EveryAyah => 1,
    }
}

#[allow(dead_code)]
pub fn relative_age(saved_at: u64) -> String {
    let now = unix_now();
    let seconds = now.saturating_sub(saved_at) / 1000;
    if seconds < 60 {
        i18n::t("time.now").to_owned()
    } else if seconds < 3600 {
        i18n::t_args("time.minutes_ago", &[("n", &num(seconds / 60))])
    } else if seconds < 86_400 {
        i18n::t_args("time.hours_ago", &[("n", &num(seconds / 3600))])
    } else {
        i18n::t_args("time.days_ago", &[("n", &num(seconds / 86_400))])
    }
}

pub fn format_bytes(bytes: u64) -> String {
    format_bytes_with(bytes, false)
}

/// Like [`format_bytes`] but with digits in logical LTR order, for standalone
/// widgets (labels, chips, counters) rather than interpolation in a sentence.
pub fn format_bytes_ltr(bytes: u64) -> String {
    format_bytes_with(bytes, true)
}

fn format_bytes_with(bytes: u64, ltr: bool) -> String {
    const MB: u64 = 1024 * 1024;
    const GB: u64 = 1024 * MB;
    let value = |text: String| -> String {
        if ltr {
            crate::ui::num_ltr(text)
        } else {
            num(text)
        }
    };
    if bytes >= GB {
        i18n::t_args(
            "bytes.gb",
            &[("v", &value(format!("{:.2}", bytes as f64 / GB as f64)))],
        )
    } else if bytes >= MB {
        i18n::t_args(
            "bytes.mb",
            &[("v", &value(format!("{:.1}", bytes as f64 / MB as f64)))],
        )
    } else if bytes >= 1024 {
        i18n::t_args(
            "bytes.kb",
            &[("v", &value(format!("{:.0}", bytes as f64 / 1024.0)))],
        )
    } else {
        i18n::t_args("bytes.bytes", &[("v", &value(bytes.to_string()))])
    }
}

// ---------------------------------------------------------------------------
// Playback state
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayState {
    Stopped,
    Loading { label: String },
    Playing,
    Paused,
    Error { message: String },
}

impl PlayState {
    pub fn is_playing(&self) -> bool {
        matches!(self, Self::Playing)
    }

    pub fn is_paused(&self) -> bool {
        matches!(self, Self::Paused)
    }

    pub fn is_loading(&self) -> bool {
        matches!(self, Self::Loading { .. })
    }

    #[allow(dead_code)]
    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error { .. })
    }

    pub fn is_active_playback(&self) -> bool {
        matches!(self, Self::Playing | Self::Paused)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RetryAction {
    Ayah { ayah: u16 },
    Full { base_ms: u64, limit_ms: Option<u64> },
}

/// Time spent with the full-surah stream. When repeat runs as a timed clip,
/// `limit_ms` is set and playback ends after that many milliseconds.
#[derive(Clone)]
pub struct FullRuntime {
    pub url: String,
    pub stream_seq: u64,
    /// Absolute offset in the surah file where this clip/stream starts.
    pub base_ms: u64,
    pub limit_ms: Option<u64>,
    pub total_bytes: Option<u64>,
    pub error_slot: Option<Arc<Mutex<Option<String>>>>,
}

#[derive(Clone)]
pub struct ActiveTrack {
    pub reciter: Reciter,
    pub surah: u8,
    pub mode: PlaybackMode,
    pub queue: PlaybackQueue,
}

impl ActiveTrack {
    #[allow(dead_code)]
    pub fn surah_meta(&self) -> Option<&'static SurahMeta> {
        surah_meta(self.surah)
    }
}

#[derive(Clone, Debug)]
pub enum TimingsEntry {
    Loading,
    Ready(Vec<AyahTiming>),
    Failed,
}

#[derive(Clone, Debug)]
pub enum SurahTextEntry {
    Loading,
    Ready(SurahText),
    Failed,
}

#[derive(Clone)]
pub enum AyahTafsirEntry {
    Loading,
    Ready(AyahTafsirBundle),
    Failed(String),
}

pub type AyahKey = (String, u8, u16);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RepeatDraftMode {
    Off,
    Ayah,
    Range,
}

#[derive(Clone, Copy)]
pub struct RepeatDraft {
    pub mode: RepeatDraftMode,
    pub times: u8,
    pub infinite: bool,
    pub start: u16,
    pub end: u16,
}

impl Default for RepeatDraft {
    fn default() -> Self {
        Self {
            mode: RepeatDraftMode::Off,
            times: 3,
            infinite: false,
            start: 1,
            end: 1,
        }
    }
}

pub enum AppEvent {
    PreviewAyahReady {
        bytes: Vec<u8>,
        label: String,
    },
    PreviewAyahFailed {
        message: String,
    },
    Catalog {
        source: Source,
        result: Result<Vec<Reciter>, String>,
    },
    Timings {
        reciter_id: String,
        surah: u8,
        result: Result<Vec<AyahTiming>, String>,
    },
    FullOpened {
        seq: u64,
        result: Result<OpenedStream, String>,
    },
    RadioOpened {
        label: String,
        seq: u64,
        result: Result<OpenedStream, String>,
    },
    AyahLoaded {
        seq: u64,
        key: AyahKey,
        ayah: u16,
        result: Result<Vec<u8>, String>,
    },
    AyahPrefetched {
        key: AyahKey,
        result: Result<Vec<u8>, String>,
    },
    SurahText {
        surah: u8,
        result: Result<SurahText, String>,
    },
    AyahTafsir {
        surah: u8,
        ayah: u16,
        book: String,
        result: Result<AyahTafsirBundle, String>,
    },
    DownloadProgress {
        key: String,
        progress: u8,
    },
    DownloadDone {
        key: String,
        size_bytes: u64,
        duration_ms: u64,
        error: Option<String>,
    },
}

// ---------------------------------------------------------------------------
// App
// ---------------------------------------------------------------------------

