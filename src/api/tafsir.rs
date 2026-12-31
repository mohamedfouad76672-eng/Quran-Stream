//! Tafsir & word-meaning provider with offline JSON caching.
//!
//! Sources (all free & keyless):
//! * التفسير المختصر (primary):
//!   `GET https://cdn.jsdelivr.net/gh/spa5k/tafsir_api@v1.2.3/tafsir/ar-tafsir-al-mukhtasar/{surah}/{ayah}.json`
//! * التفسير الميسّر (fallback):
//!   `GET https://api.alquran.cloud/v1/ayah/{surah}:{ayah}/ar.muyassar`
//! * معاني الكلمات (السراج في بيان غريب القرآن):
//!   `GET https://cdn.jsdelivr.net/gh/spa5k/tafsir_api@v1.2.3/tafsir/asseraj-fi-bayan-gharib-alquran/{surah}/{ayah}.json`

#![allow(dead_code)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use reqwest::Client;
use serde::{Deserialize, Serialize};

use super::{ApiError, get_json_retry};
use crate::cache::catalog_cache_dir;

pub const TAFSIR_API_BASE: &str = "https://cdn.jsdelivr.net/gh/spa5k/tafsir_api@v1.2.3/tafsir";
pub const ALQURAN_AYAH_URL: &str = "https://api.alquran.cloud/v1/ayah";

pub const MUKHTASAR_SLUG: &str = "ar-tafsir-al-mukhtasar";
pub const WORD_MEANINGS_SLUG: &str = "al-muyassar-fi-al-gharib";
pub const QURAN_DATA_GHARIB_BASE: &str = "https://raw.githubusercontent.com/meibassam/Quran-Data-JSON/main/gharib/ar/quranpedia-tafsir-2013";

#[derive(Debug, Clone, Copy)]
pub struct TafsirBookSpec {
    pub slug: &'static str,
    pub label_ar: &'static str,
    pub label_en: &'static str,
}

pub const TAFSIR_BOOKS: &[TafsirBookSpec] = &[
    TafsirBookSpec {
        slug: "ar-tafsir-al-mukhtasar",
        label_ar: "المختصر",
        label_en: "Al-Mukhtasar",
    },
    TafsirBookSpec {
        slug: "ar-tafsir-muyassar",
        label_ar: "الميسّر",
        label_en: "Al-Muyassar",
    },
    TafsirBookSpec {
        slug: "ar-tafseer-al-saddi",
        label_ar: "السعدي",
        label_en: "As-Sa'di",
    },
    TafsirBookSpec {
        slug: "ar-tafsir-ibn-kathir",
        label_ar: "ابن كثير",
        label_en: "Ibn Kathir",
    },
    TafsirBookSpec {
        slug: "ar-tafsir-al-tabari",
        label_ar: "الطبري",
        label_en: "At-Tabari",
    },
    TafsirBookSpec {
        slug: "ar-tafseer-al-qurtubi",
        label_ar: "القرطبي",
        label_en: "Al-Qurtubi",
    },
    TafsirBookSpec {
        slug: "ar-tafsir-al-jalalayn",
        label_ar: "الجلالين",
        label_en: "Al-Jalalayn",
    },
];

pub fn tafsir_book_label(slug: &str) -> &'static str {
    let spec = TAFSIR_BOOKS
        .iter()
        .find(|b| b.slug == slug)
        .unwrap_or(&TAFSIR_BOOKS[0]);
    if crate::ui::i18n::is_rtl() {
        spec.label_ar
    } else {
        spec.label_en
    }
}

pub fn tafsir_book_source_ar(slug: &str) -> &'static str {
    match slug {
        "ar-tafsir-al-mukhtasar" => "المختصر في تفسير القرآن الكريم",
        "ar-tafsir-muyassar" => "التفسير الميسّر",
        "ar-tafseer-al-saddi" => "تفسير السعدي",
        "ar-tafsir-ibn-kathir" => "تفسير ابن كثير",
        "ar-tafsir-al-tabari" => "تفسير الطبري",
        "ar-tafseer-al-qurtubi" => "تفسير القرطبي",
        "ar-tafsir-al-jalalayn" => "تفسير الجلالين",
        _ => "المختصر في تفسير القرآن الكريم",
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AyahTafsirBundle {
    pub surah: u8,
    pub ayah: u16,
    pub mukhtasar: String,
    pub mukhtasar_source: String,
    #[serde(default)]
    pub word_meanings: Option<String>,
    #[serde(default)]
    pub word_meanings_source: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Spa5kAyahResponse {
    text: String,
}

#[derive(Debug, Deserialize)]
struct QuranDataSurahResponse {
    #[serde(default)]
    ayahs: std::collections::HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct AlQuranAyahResponse {
    data: AlQuranAyahData,
}

#[derive(Debug, Deserialize)]
struct AlQuranAyahData {
    text: String,
}

fn clean_text(raw: &str) -> String {
    // Remove BOM, normalize newlines, and strip any simple HTML tags if present.
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.trim_start_matches('\u{FEFF}').chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            '\r' => {}
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    // Collapse excessive blank lines while keeping meaningful paragraph breaks.
    let mut lines: Vec<&str> = Vec::new();
    for line in out.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if lines.last().is_some_and(|l| !l.is_empty()) {
                lines.push("");
            }
        } else {
            lines.push(trimmed);
        }
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

fn ayah_cache_path(surah: u8, ayah: u16) -> PathBuf {
    catalog_cache_dir()
        .join("tafsir_ayah")
        .join(format!("s{surah:03}_a{ayah:03}.json"))
}

fn gharib_surah_cache_path(surah: u8) -> PathBuf {
    catalog_cache_dir()
        .join("gharib_surah")
        .join(format!("{surah:03}.json"))
}

fn load_cached_gharib_surah(surah: u8) -> Option<QuranDataSurahResponse> {
    let bytes = std::fs::read(gharib_surah_cache_path(surah)).ok()?;
    serde_json::from_slice::<QuranDataSurahResponse>(&bytes).ok()
}

fn save_cached_gharib_surah(surah: u8, raw_bytes: &[u8]) {
    let path = gharib_surah_cache_path(surah);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, raw_bytes).is_ok() && std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// Detect stale long tafsir text previously stored in `word_meanings` from
/// `asseraj-fi-bayan-gharib-alquran` on `spa5k/tafsir_api`.
fn looks_like_stale_tafsir(bundle: &AyahTafsirBundle) -> bool {
    let Some(wm) = bundle.word_meanings.as_deref() else {
        return false;
    };
    bundle.word_meanings_source.as_deref() == Some("السراج في بيان غريب القرآن")
        && (wm.trim_start().starts_with('(') || wm.chars().count() > 260)
}

async fn fetch_real_word_meanings(
    client: &Client,
    surah: u8,
    ayah: u16,
) -> (Option<String>, Option<String>) {
    // 1. Primary: per-surah concise word meanings from meibassam/Quran-Data-JSON
    //    (معاني الكلمات من كتاب السراج في بيان غريب القرآن · محمد الخضيري).
    //    Protected by a per-surah async mutex so preloading 20 ayahs downloads the
    //    surah JSON at most once.
    static GHARIB_SURAH_LOCKS: OnceLock<
        tokio::sync::Mutex<HashMap<u8, Arc<tokio::sync::Mutex<()>>>>,
    > = OnceLock::new();
    let surah_lock = {
        let map = GHARIB_SURAH_LOCKS.get_or_init(|| tokio::sync::Mutex::new(HashMap::new()));
        let mut guard = map.lock().await;
        guard
            .entry(surah)
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    };
    let surah_data = {
        let _dl_guard = surah_lock.lock().await;
        match load_cached_gharib_surah(surah) {
            Some(data) => Some(data),
            None => {
                let url = format!("{QURAN_DATA_GHARIB_BASE}/{surah:03}.json");
                match client.get(&url).send().await {
                    Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                        Ok(bytes) => {
                            if let Ok(parsed) =
                                serde_json::from_slice::<QuranDataSurahResponse>(&bytes)
                            {
                                save_cached_gharib_surah(surah, &bytes);
                                Some(parsed)
                            } else {
                                None
                            }
                        }
                        Err(_) => None,
                    },
                    _ => None,
                }
            }
        }
    };
    if let Some(data) = surah_data
        && let Some(raw) = data.ayahs.get(&ayah.to_string())
    {
        let cleaned = clean_text(raw);
        if !cleaned.is_empty() {
            return (
                Some(cleaned),
                Some("السراج في بيان غريب القرآن (الخضيري)".to_owned()),
            );
        }
    }

    // 2. Fallback: الميسّر في الغريب from spa5k/tafsir_api@v1.2.3.
    let fallback_url = format!("{TAFSIR_API_BASE}/{WORD_MEANINGS_SLUG}/{surah}/{ayah}.json");
    if let Ok(res) = get_json_retry::<Spa5kAyahResponse>(client, &fallback_url).await {
        let cleaned = clean_text(&res.text);
        if !cleaned.is_empty() {
            return (Some(cleaned), Some("الميسّر في الغريب".to_owned()));
        }
    }

    (None, None)
}

fn ayah_book_cache_path(surah: u8, ayah: u16, slug: &str) -> PathBuf {
    if slug == MUKHTASAR_SLUG {
        return ayah_cache_path(surah, ayah);
    }
    catalog_cache_dir()
        .join("tafsir_ayah")
        .join(slug)
        .join(format!("s{surah:03}_a{ayah:03}.json"))
}

pub fn load_cached_ayah(surah: u8, ayah: u16) -> Option<AyahTafsirBundle> {
    let bytes = std::fs::read(ayah_cache_path(surah, ayah)).ok()?;
    serde_json::from_slice::<AyahTafsirBundle>(&bytes).ok()
}

pub fn load_cached_ayah_book(surah: u8, ayah: u16, slug: &str) -> Option<AyahTafsirBundle> {
    let bytes = std::fs::read(ayah_book_cache_path(surah, ayah, slug)).ok()?;
    let bundle = serde_json::from_slice::<AyahTafsirBundle>(&bytes).ok()?;
    if looks_like_stale_tafsir(&bundle) {
        return None;
    }
    Some(bundle)
}

fn save_cached_ayah(bundle: &AyahTafsirBundle) {
    save_cached_ayah_book(bundle, MUKHTASAR_SLUG);
}

fn save_cached_ayah_book(bundle: &AyahTafsirBundle, slug: &str) {
    let path = ayah_book_cache_path(bundle.surah, bundle.ayah, slug);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec(bundle) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, &bytes).is_ok() && std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

/// Fetch التفسير المختصر and معاني الكلمات for a single ayah (cached offline).
pub async fn fetch_ayah_tafsir(
    client: &Client,
    surah: u8,
    ayah: u16,
    offline: bool,
) -> Result<AyahTafsirBundle, ApiError> {
    if !(1..=114).contains(&surah) || ayah == 0 {
        return Err(ApiError::InvalidQuery(format!(
            "invalid ayah reference {surah}:{ayah}"
        )));
    }
    if let Some(cached) = load_cached_ayah(surah, ayah)
        && !looks_like_stale_tafsir(&cached)
    {
        return Ok(cached);
    }
    if offline {
        return Err(ApiError::Network(
            crate::ui::i18n::t("tafsir.offline_missing").to_owned(),
        ));
    }

    let mukhtasar_url = format!("{TAFSIR_API_BASE}/{MUKHTASAR_SLUG}/{surah}/{ayah}.json");

    // Fetch التفسير المختصر and real concise word meanings concurrently.
    let (mukhtasar_res, (word_meanings, word_meanings_source)) = tokio::join!(
        get_json_retry::<Spa5kAyahResponse>(client, &mukhtasar_url),
        fetch_real_word_meanings(client, surah, ayah),
    );

    let (mukhtasar, mukhtasar_source) = match mukhtasar_res {
        Ok(res) if !clean_text(&res.text).is_empty() => (
            clean_text(&res.text),
            "المختصر في تفسير القرآن الكريم".to_owned(),
        ),
        _ => {
            let fallback_url = format!("{ALQURAN_AYAH_URL}/{surah}:{ayah}/ar.muyassar");
            let res: AlQuranAyahResponse = get_json_retry(client, &fallback_url).await?;
            (clean_text(&res.data.text), "التفسير الميسّر".to_owned())
        }
    };

    let bundle = AyahTafsirBundle {
        surah,
        ayah,
        mukhtasar,
        mukhtasar_source,
        word_meanings,
        word_meanings_source,
    };
    save_cached_ayah(&bundle);
    Ok(bundle)
}

/// Fetch a specific Arabic tafsir book (plus معاني الكلمات) for a single ayah.
pub async fn fetch_ayah_tafsir_book(
    client: &Client,
    surah: u8,
    ayah: u16,
    slug: &str,
    offline: bool,
) -> Result<AyahTafsirBundle, ApiError> {
    if slug == MUKHTASAR_SLUG {
        return fetch_ayah_tafsir(client, surah, ayah, offline).await;
    }
    if !(1..=114).contains(&surah) || ayah == 0 {
        return Err(ApiError::InvalidQuery(format!(
            "invalid ayah reference {surah}:{ayah}"
        )));
    }
    if let Some(cached) = load_cached_ayah_book(surah, ayah, slug)
        && !looks_like_stale_tafsir(&cached)
    {
        return Ok(cached);
    }
    if offline {
        return Err(ApiError::Network(
            crate::ui::i18n::t("tafsir.offline_missing").to_owned(),
        ));
    }

    let tafsir_url = format!("{TAFSIR_API_BASE}/{slug}/{surah}/{ayah}.json");
    let (tafsir_res, (word_meanings, word_meanings_source)) = tokio::join!(
        get_json_retry::<Spa5kAyahResponse>(client, &tafsir_url),
        fetch_real_word_meanings(client, surah, ayah),
    );
    let text = clean_text(&tafsir_res?.text);
    if text.is_empty() {
        return Err(ApiError::Network(
            crate::ui::i18n::t("tafsir.offline_missing").to_owned(),
        ));
    }
    let bundle = AyahTafsirBundle {
        surah,
        ayah,
        mukhtasar: text,
        mukhtasar_source: tafsir_book_source_ar(slug).to_owned(),
        word_meanings,
        word_meanings_source,
    };
    save_cached_ayah_book(&bundle, slug);
    Ok(bundle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_bom_and_whitespace() {
        assert_eq!(clean_text("\u{FEFF}  معنى الكلمة  \n"), "معنى الكلمة");
    }

    #[test]
    fn builds_stable_cache_path() {
        let p = ayah_cache_path(2, 255);
        assert!(p.ends_with("s002_a255.json"));
    }
}
