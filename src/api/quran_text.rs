//! Authentic Uthmani Quran text provider via Al-Quran Cloud API v1.
//!
//! * Endpoint: `GET https://api.alquran.cloud/v1/surah/{surah}/quran-uthmani`
//! * Cached locally as JSON so each surah is fetched at most once and works offline.
//!
//! Text is returned in logical Unicode order with full harakat so `egui 0.38`
//! (`harfrust`) + Amiri render authentic Uthmani calligraphy natively.

use std::path::PathBuf;

use reqwest::Client;
use serde::{Deserialize, Serialize};

use super::{ApiError, get_json_retry};
use crate::cache::catalog_cache_dir;

pub const ALQURAN_SURAH_URL: &str = "https://api.alquran.cloud/v1/surah";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SurahText {
    pub surah: u8,
    pub ayahs: Vec<AyahText>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AyahText {
    pub number: u16,
    pub text: String,
    #[serde(default)]
    pub page: Option<u16>,
    #[serde(default)]
    pub juz: Option<u8>,
}

#[derive(Debug, Deserialize)]
struct ApiResponse {
    data: ApiSurahData,
}

#[derive(Debug, Deserialize)]
struct ApiSurahData {
    number: u8,
    ayahs: Vec<ApiAyah>,
}

#[derive(Debug, Deserialize)]
struct ApiAyah {
    #[serde(rename = "numberInSurah")]
    number_in_surah: u16,
    text: String,
    #[serde(default)]
    page: Option<u16>,
    #[serde(default)]
    juz: Option<u8>,
}

fn cache_path(surah: u8) -> PathBuf {
    catalog_cache_dir()
        .join("text")
        .join(format!("surah_{surah:03}.json"))
}

pub fn load_cached(surah: u8) -> Option<SurahText> {
    let path = cache_path(surah);
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice::<SurahText>(&bytes).ok()
}

fn save_cached(text: &SurahText) {
    let path = cache_path(text.surah);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec(text) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, &bytes).is_ok() {
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

fn clean_ayah_text(raw: &str) -> String {
    raw.trim_start_matches('\u{FEFF}').trim().to_owned()
}

/// Fetch Uthmani text for a surah, checking disk cache first.
pub async fn fetch_surah_text(
    client: &Client,
    surah: u8,
    offline: bool,
) -> Result<SurahText, ApiError> {
    if !(1..=114).contains(&surah) {
        return Err(ApiError::InvalidQuery(format!(
            "invalid surah number {surah}"
        )));
    }
    if let Some(cached) = load_cached(surah) {
        return Ok(cached);
    }
    if offline {
        return Err(ApiError::Network(
            "Offline mode: surah text not cached yet.".to_owned(),
        ));
    }
    let url = format!("{ALQURAN_SURAH_URL}/{surah}/quran-uthmani");
    let response: ApiResponse = get_json_retry(client, &url).await?;
    let ayahs = response
        .data
        .ayahs
        .into_iter()
        .map(|a| AyahText {
            number: a.number_in_surah,
            text: clean_ayah_text(&a.text),
            page: a.page,
            juz: a.juz,
        })
        .collect();
    let result = SurahText {
        surah: response.data.number,
        ayahs,
    };
    save_cached(&result);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_leading_bom_and_whitespace() {
        assert_eq!(clean_ayah_text("\u{FEFF}  بِسْمِ ٱللَّهِ  "), "بِسْمِ ٱللَّهِ");
    }
}
