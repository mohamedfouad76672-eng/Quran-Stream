//! Unified reciter, audio-query, and ayah-timing models shared by every source.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::data::ayah_count;

use super::ApiError;

/// A public audio source known to the catalog layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    Mp3Quran,
    EveryAyah,
}

impl Source {
    pub const ALL: [Source; 2] = [Source::Mp3Quran, Source::EveryAyah];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Mp3Quran => "mp3quran",
            Self::EveryAyah => "everyayah",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Mp3Quran => "MP3Quran",
            Self::EveryAyah => "EveryAyah",
        }
    }

    /// What one playback item contains for this source.
    pub const fn mode(self) -> PlaybackMode {
        match self {
            Self::Mp3Quran => PlaybackMode::FullSurah,
            Self::EveryAyah => PlaybackMode::AyahByAyah,
        }
    }
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Granularity of one playback item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlaybackMode {
    /// One MP3 per surah (MP3Quran).
    FullSurah,
    /// One MP3 per ayah (EveryAyah).
    AyahByAyah,
}

impl PlaybackMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::FullSurah => crate::ui::i18n::t("mode.full_surah"),
            Self::AyahByAyah => crate::ui::i18n::t("mode.ayah_by_ayah"),
        }
    }

    /// Locale-independent identifier for filters/category keys.
    pub const fn key(self) -> &'static str {
        match self {
            Self::FullSurah => "full_surah",
            Self::AyahByAyah => "ayah_by_ayah",
        }
    }
}

/// Source-specific fields needed to resolve an audio URL.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum AudioLocator {
    /// MP3Quran v4: `base_url` + `pattern` (for example `{surah:03d}.mp3`).
    /// `folder` is the recitation code such as `mishary-alafasy/r1`, used by timing endpoints.
    SurahFiles {
        base_url: String,
        pattern: String,
        folder: String,
    },
    /// EveryAyah: `{base_url}/{subfolder}/{surah:03d}{ayah:03d}.mp3`.
    AyahFiles { base_url: String, subfolder: String },
}

/// The app's unified reciter/recitation model.
///
/// Both APIs expose recitations rather than one row per person, so a single
/// reciter (for example, Abdul Basit) can appear more than once with a
/// different riwayah, style, or bitrate.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reciter {
    pub id: String,
    pub name: String,
    pub arabic_name: Option<String>,
    pub source: Source,
    /// Normalized English style such as `murattal`, `mujawwad`, or `muallim`.
    pub style: Option<String>,
    /// Normalized bitrate such as `64kbps`, when the source publishes it.
    pub bitrate: Option<String>,
    /// Arabic riwayah name, when the source publishes it.
    pub riwayah: Option<String>,
    /// Surahs 1..=114 for which this recitation has audio.
    pub surahs: Vec<u8>,
    pub has_ayah_timings: bool,
    pub locator: AudioLocator,
}

impl Reciter {
    pub fn mode(&self) -> PlaybackMode {
        self.source.mode()
    }

    pub fn supports_surah(&self, surah: u8) -> bool {
        self.surahs.binary_search(&surah).is_ok()
    }

    pub fn is_complete(&self) -> bool {
        self.surahs.len() == 114
    }

    pub fn pretty_style(&self) -> Option<String> {
        self.style.as_deref().map(pretty_style)
    }

    pub fn pretty_bitrate(&self) -> Option<String> {
        self.bitrate.as_deref().map(pretty_bitrate)
    }

    /// Arabic display name, falling back to a known lookup for EveryAyah entries
    /// and finally to the source's own (Latin) name.
    pub fn display_name(&self) -> String {
        if let Some(arabic) = &self.arabic_name
            && !arabic.trim().is_empty()
        {
            return arabic.clone();
        }
        if let AudioLocator::AyahFiles { subfolder, .. } = &self.locator
            && let Some(arabic) = everyayah_arabic_name(&self.name, subfolder)
        {
            return arabic.to_owned();
        }
        self.name.clone()
    }

    /// Short tag for the compact sidebar rows.
    #[allow(dead_code)]
    pub fn sidebar_tag(&self) -> String {
        match self.source {
            Source::Mp3Quran => crate::ui::i18n::t("tag.complete").to_owned(),
            Source::EveryAyah => self
                .bitrate
                .as_deref()
                .map(compact_bitrate)
                .unwrap_or_else(|| crate::ui::i18n::t("tag.ayah").to_owned()),
        }
    }

    /// Case-insensitive, token-wise search across name, Arabic name, style,
    /// riwayah, bitrate, and source label.
    pub fn matches_query(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return true;
        }
        let mut haystack = String::with_capacity(160);
        haystack.push_str(&self.name);
        haystack.push(' ');
        haystack.push_str(&self.display_name());
        haystack.push(' ');
        if let Some(arabic) = &self.arabic_name {
            haystack.push_str(arabic);
            haystack.push(' ');
        }
        if let Some(style) = &self.style {
            haystack.push_str(style);
            haystack.push(' ');
            haystack.push_str(&pretty_style(style));
            haystack.push(' ');
        }
        if let Some(riwayah) = &self.riwayah {
            haystack.push_str(riwayah);
            haystack.push(' ');
        }
        if let Some(bitrate) = &self.bitrate {
            haystack.push_str(bitrate);
            haystack.push(' ');
        }
        haystack.push_str(self.source.label());
        haystack.push(' ');
        haystack.push_str(self.mode().label());
        let haystack = haystack.to_lowercase();

        query
            .split_whitespace()
            .all(|token| haystack.contains(token))
    }

    /// The two-letter monogram shown while the sidebar is collapsed.
    pub fn monogram(&self) -> String {
        let display = self.display_name();
        let mut letters = display
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .filter_map(|word| word.chars().next())
            .map(|c| c.to_ascii_uppercase());
        let first = letters.next().unwrap_or('?');
        let second = letters.next();
        match second {
            Some(second) => format!("{first}{second}"),
            None => first.to_string(),
        }
    }

    /// Arabic summary line shown under the reciter name. Kept free of any
    /// Latin script so it renders correctly in egui's non-bidi text layout.
    #[allow(dead_code)]
    pub fn source_summary(&self) -> String {
        let mut parts: Vec<String> = vec![self.mode().label().to_owned()];
        if let Some(style) = self.pretty_style() {
            parts.push(style);
        }
        if let Some(riwayah) = &self.riwayah
            && !riwayah.trim().is_empty()
            && riwayah
                .chars()
                .any(|c| ('\u{0600}'..='\u{06FF}').contains(&c))
        {
            parts.push(riwayah.clone());
        }
        parts.join(" · ")
    }
}

/// Normalized, locale-independent style id ("murattal", "mujawwad", …).
pub fn style_key(style: &str) -> Option<&'static str> {
    match style.to_ascii_lowercase().as_str() {
        "murattal" => Some("murattal"),
        "mujawwad" => Some("mujawwad"),
        "muallim" | "mu'allim" => Some("muallim"),
        "featured" => Some("featured"),
        "archival" => Some("archival"),
        _ => None,
    }
}

/// Localized label for a normalized style id (see [`style_key`]).
pub fn style_label(key: &str) -> &'static str {
    crate::ui::i18n::t(match key {
        "murattal" => "style.murattal",
        "mujawwad" => "style.mujawwad",
        "muallim" => "style.muallim",
        "featured" => "style.featured",
        _ => "style.archival",
    })
}

pub fn pretty_style(style: &str) -> String {
    match style_key(style) {
        Some(key) => style_label(key).to_owned(),
        None => {
            let lowered = style.to_ascii_lowercase();
            let mut chars = lowered.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        }
    }
}

/// Known Arabic names for EveryAyah recitations, matched against the Latin
/// name/subfolder published by everyayah.com.
pub fn everyayah_arabic_name(name: &str, subfolder: &str) -> Option<&'static str> {
    let lower = format!(
        "{} {}",
        name.to_ascii_lowercase(),
        subfolder.to_ascii_lowercase()
    );
    let has = |needle: &str| lower.contains(needle);
    // Translations and multi-language packs first.
    if has("english") {
        return Some("ترجمة إنجليزية");
    }
    if has("persian") {
        return Some("ترجمة فارسية");
    }
    if has("urdu") {
        return Some("ترجمة أردية");
    }
    if has("bosnian") {
        return Some("ترجمة بوسنية");
    }
    if has("multilanguage") {
        return Some("عبد الله بصفر — تلاوات مترجمة");
    }
    if has("balayev") {
        return Some("ترجمة أذربيجانية");
    }
    if has("karim mansoori") || has("karim_mansoori") {
        return Some("كريم منصوري");
    }
    if has("parhizgar") {
        return Some("شهرام بارفيزغار");
    }
    if has("abdulsamad") {
        return Some("عبد الصمد");
    }
    if has("abdul basit") || has("abdul_basit") {
        return Some("عبد الباسط عبد الصمد");
    }
    if has("basfar") {
        return Some("عبد الله بصفر");
    }
    if has("as-sudais") || has("sudais") {
        return Some("عبد الرحمن السديس");
    }
    if has("shaatree") {
        return Some("أبو بكر الشاطري");
    }
    if has("ajamy") || has("ajamy") {
        return Some("أحمد بن علي العجمي");
    }
    if has("alafasy") {
        return Some("مشاري راشد العفاسي");
    }
    if has("ghamadi") {
        return Some("سعد الغامدي");
    }
    if has("hani rifai") {
        return Some("هاني الرفاعي");
    }
    if has("husary") {
        return Some("محمود خليل الحصري");
    }
    if has("hudhaify") {
        return Some("علي الحذيفي");
    }
    if has("ibrahim akhdar") {
        return Some("إبراهيم الأخضر");
    }
    if has("muaiqly") {
        return Some("ماهر المعيقلي");
    }
    if has("minshawy") || has("menshawi") {
        return Some("محمد صديق المنشاوي");
    }
    if has("tablaway") {
        return Some("محمد محمود الطبلاوي");
    }
    if has("ayyoub") {
        return Some("محمد أيوب");
    }
    if has("jibreel") {
        return Some("محمد جبريل");
    }
    if has("mustafa ismail") {
        return Some("مصطفى إسماعيل");
    }
    if has("shuraym") {
        return Some("سعود الشريم");
    }
    if has("bukhatir") {
        return Some("صلاح بو خاطر");
    }
    if has("muhsin al qasim") || has("muhsin_al_qasim") {
        return Some("محسن القاسم");
    }
    if has("juhaynee") || has("juhany") {
        return Some("عبد الله عواد الجهني");
    }
    if has("budair") {
        return Some("صلاح البدير");
    }
    if has("matroud") {
        return Some("عبد الله المطرود");
    }
    if has("neana") {
        return Some("أحمد نعينع");
    }
    if has("abdulkareem") {
        return Some("محمد عبد الكريم");
    }
    if has("tunaiji") {
        return Some("خليفة الطنيجي");
    }
    if has("al-banna") || has("albanna") {
        return Some("محمود علي البنا");
    }
    if has("al-dosary") {
        return Some("إبراهيم الدوسري");
    }
    if has("sahl_yassin") || has("sahl yassin") {
        return Some("سهل ياسين");
    }
    if has("yassin") || has("jazaery") {
        return Some("ياسين الجزائري");
    }
    if has("qahtanee") || has("qahtani") {
        return Some("خالد القحطاني");
    }
    if has("dussary") || has("dosary") && has("yasser") {
        return Some("ياسر الدوسري");
    }
    if has("alqatami") {
        return Some("ناصر القطامي");
    }
    if has("suesy") {
        return Some("علي حجاج السويسي");
    }
    if has("alili") {
        return Some("عزيز العليلي");
    }
    if has("salamah") {
        return Some("ياسر سلامة");
    }
    if has("alaqimy") {
        return Some("أكرم العلاقمي");
    }
    if has("ali jaber") || has("ali_jaber") {
        return Some("علي جابر");
    }
    if has("fares abbad") || has("fares_abbad") {
        return Some("فارس عباد");
    }
    if has("ayman sowaid") || has("ayman_sowaid") {
        return Some("أيمن سويد");
    }
    None
}

pub fn pretty_bitrate(bitrate: &str) -> String {
    let trimmed = bitrate.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with("kbps") {
        let number = lower.trim_end_matches("kbps");
        format!("{number} kbps")
    } else if lower.ends_with('k') {
        format!("{} kbps", lower.trim_end_matches('k'))
    } else {
        trimmed.to_owned()
    }
}

#[allow(dead_code)]
fn compact_bitrate(bitrate: &str) -> String {
    let lower = bitrate.trim().to_ascii_lowercase();
    if let Some(number) = lower.strip_suffix("kbps") {
        format!("{number}k")
    } else if let Some(number) = lower.strip_suffix('k') {
        format!("{number}k")
    } else {
        lower
    }
}

/// A request for one playable item. Constructed by the app so that URL
/// resolution is always deterministic and testable.
#[derive(Clone, Debug)]
pub struct AudioQuery {
    pub reciter_id: String,
    pub surah: u8,
    pub ayah: Option<u16>,
    pub mode: PlaybackMode,
}

impl AudioQuery {
    pub fn full_surah(reciter: &Reciter, surah: u8) -> Self {
        Self {
            reciter_id: reciter.id.clone(),
            surah,
            ayah: None,
            mode: PlaybackMode::FullSurah,
        }
    }

    pub fn ayah(reciter: &Reciter, surah: u8, ayah: u16) -> Self {
        Self {
            reciter_id: reciter.id.clone(),
            surah,
            ayah: Some(ayah),
            mode: PlaybackMode::AyahByAyah,
        }
    }
}

/// Resolve the MP3 URL for a reciter using the source-specific rules.
///
/// * MP3Quran: `<server_url>/<surah_number:03d>.mp3`
/// * EveryAyah: `https://everyayah.com/data/{subfolder}/{surah:03d}{ayah:03d}.mp3`
pub fn resolve_audio_url(reciter: &Reciter, query: &AudioQuery) -> Result<String, ApiError> {
    if reciter.id != query.reciter_id {
        return Err(ApiError::InvalidQuery(format!(
            "query reciter '{}' does not match '{}'",
            query.reciter_id, reciter.id
        )));
    }
    if query.mode != reciter.mode() {
        return Err(ApiError::UnsupportedMode {
            reciter: reciter.name.clone(),
            requested: query.mode.label(),
            supported: reciter.mode().label(),
        });
    }
    let count = ayah_count(query.surah)
        .ok_or_else(|| ApiError::InvalidQuery(format!("surah {} is out of range", query.surah)))?;
    if !reciter.supports_surah(query.surah) {
        return Err(ApiError::SurahUnavailable {
            reciter: reciter.name.clone(),
            surah: query.surah,
        });
    }

    match (&reciter.locator, query.mode) {
        (
            AudioLocator::SurahFiles {
                base_url, pattern, ..
            },
            PlaybackMode::FullSurah,
        ) => {
            let file = pattern
                .replace("{surah:03d}", &format!("{:03}", query.surah))
                .replace("{surah}", &query.surah.to_string());
            Ok(format!(
                "{}/{}",
                base_url.trim_end_matches('/'),
                file.trim_start_matches('/')
            ))
        }
        (
            AudioLocator::AyahFiles {
                base_url,
                subfolder,
            },
            PlaybackMode::AyahByAyah,
        ) => {
            let ayah = query.ayah.ok_or_else(|| {
                ApiError::InvalidQuery("ayah number is required for ayah-by-ayah playback".into())
            })?;
            if ayah == 0 || ayah > count {
                return Err(ApiError::InvalidQuery(format!(
                    "ayah {ayah} is out of range for surah {} (1..={count})",
                    query.surah
                )));
            }
            Ok(format!(
                "{}/{}/{:03}{:03}.mp3",
                base_url.trim_end_matches('/'),
                subfolder.trim_matches('/'),
                query.surah,
                ayah
            ))
        }
        _ => Err(ApiError::UnsupportedMode {
            reciter: reciter.name.clone(),
            requested: query.mode.label(),
            supported: reciter.mode().label(),
        }),
    }
}

/// One ayah interval in a full-surah MP3.
///
/// `ayah == 0` is the basmalah and `ayah == -1` is the istiadhah; regular
/// ayahs are 1-based. Entries are kept in playback order because some
/// recitations repeat an ayah inside the audio file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AyahTiming {
    pub ayah: i16,
    pub start_ms: u64,
    pub end_ms: u64,
}

impl AyahTiming {
    pub fn duration_ms(&self) -> u64 {
        self.end_ms.saturating_sub(self.start_ms)
    }
}

/// First timing entry for a given 1-based ayah, in playback order.
pub fn timing_for_ayah(timings: &[AyahTiming], ayah: u16) -> Option<&AyahTiming> {
    timings.iter().find(|timing| timing.ayah == ayah as i16)
}

/// Which regular ayah is being recited at `position_ms`.
///
/// Entries are walked in playback order; a position in a short gap keeps the
/// previous ayah active. Istiadhah and basmalah (ayah <= 0) return `None`
/// until ayah 1 starts.
pub fn ayah_at_ms(timings: &[AyahTiming], position_ms: u64) -> Option<u16> {
    let mut current = None;
    for timing in timings {
        if timing.start_ms > position_ms {
            break;
        }
        if timing.ayah >= 1 {
            current = Some(timing.ayah as u16);
        }
    }
    current
}

/// End of the last timed interval, used as the full-surah duration.
pub fn timings_total_duration_ms(timings: &[AyahTiming]) -> Option<u64> {
    timings.iter().map(|timing| timing.end_ms).max()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mp3quran_sample() -> Reciter {
        Reciter {
            id: "mp3quran:118".into(),
            name: "Mishary Rashid Alafasy".into(),
            arabic_name: Some("مشاري راشد العفاسي".into()),
            source: Source::Mp3Quran,
            style: Some("murattal".into()),
            bitrate: None,
            riwayah: Some("حفص عن عاصم".into()),
            surahs: (1..=114).collect(),
            has_ayah_timings: true,
            locator: AudioLocator::SurahFiles {
                base_url: "https://server8.mp3quran.net/afs/".into(),
                pattern: "{surah:03d}.mp3".into(),
                folder: "mishary-alafasy/r1".into(),
            },
        }
    }

    fn everyayah_sample() -> Reciter {
        Reciter {
            id: "everyayah:15".into(),
            name: "Alafasy".into(),
            arabic_name: None,
            source: Source::EveryAyah,
            style: Some("murattal".into()),
            bitrate: Some("128kbps".into()),
            riwayah: None,
            surahs: (1..=114).collect(),
            has_ayah_timings: false,
            locator: AudioLocator::AyahFiles {
                base_url: "https://everyayah.com/data".into(),
                subfolder: "Alafasy_128kbps".into(),
            },
        }
    }

    #[test]
    fn resolves_mp3quran_full_surah_url() {
        let reciter = mp3quran_sample();
        let query = AudioQuery::full_surah(&reciter, 1);
        assert_eq!(
            resolve_audio_url(&reciter, &query).unwrap(),
            "https://server8.mp3quran.net/afs/001.mp3"
        );
    }

    #[test]
    fn resolves_everyayah_ayah_url() {
        let reciter = everyayah_sample();
        let query = AudioQuery::ayah(&reciter, 2, 255);
        assert_eq!(
            resolve_audio_url(&reciter, &query).unwrap(),
            "https://everyayah.com/data/Alafasy_128kbps/002255.mp3"
        );
    }

    #[test]
    fn rejects_mode_mismatch_and_bad_ayah() {
        let mp3 = mp3quran_sample();
        let wrong_mode = AudioQuery {
            reciter_id: mp3.id.clone(),
            surah: 1,
            ayah: Some(1),
            mode: PlaybackMode::AyahByAyah,
        };
        assert!(matches!(
            resolve_audio_url(&mp3, &wrong_mode),
            Err(ApiError::UnsupportedMode { .. })
        ));

        let everyayah = everyayah_sample();
        let bad_ayah = AudioQuery::ayah(&everyayah, 1, 8);
        assert!(matches!(
            resolve_audio_url(&everyayah, &bad_ayah),
            Err(ApiError::InvalidQuery(_))
        ));
    }

    #[test]
    fn timings_map_positions_to_ayahs() {
        let timings = vec![
            AyahTiming {
                ayah: 0,
                start_ms: 0,
                end_ms: 4_000,
            },
            AyahTiming {
                ayah: 1,
                start_ms: 6_921,
                end_ms: 12_790,
            },
            AyahTiming {
                ayah: 2,
                start_ms: 13_289,
                end_ms: 19_620,
            },
        ];
        assert_eq!(ayah_at_ms(&timings, 0), None);
        assert_eq!(ayah_at_ms(&timings, 7_000), Some(1));
        assert_eq!(ayah_at_ms(&timings, 13_000), Some(1));
        assert_eq!(ayah_at_ms(&timings, 15_000), Some(2));
        assert_eq!(ayah_at_ms(&timings, 99_000), Some(2));
        assert_eq!(timings_total_duration_ms(&timings), Some(19_620));
    }

    #[test]
    fn search_and_labels() {
        let reciter = everyayah_sample();
        assert!(reciter.matches_query("alafasy 128"));
        assert!(reciter.matches_query("everyayah آية"));
        assert!(reciter.matches_query("مشاري"));
        assert!(!reciter.matches_query("sudais"));
        assert_eq!(reciter.sidebar_tag(), "128k");
        assert_eq!(reciter.display_name(), "مشاري راشد العفاسي");
        assert_eq!(reciter.monogram(), "مر");
        assert_eq!(pretty_style("muallim"), "معلّم");
        assert_eq!(pretty_bitrate("64Kbps"), "64 kbps");
    }
}
