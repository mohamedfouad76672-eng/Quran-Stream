//! EveryAyah provider: ayah-by-ayah MP3s and the reciter metadata map.
//!
//! * Catalog: `GET https://everyayah.com/data/recitations.js`
//! * Audio:   `GET https://everyayah.com/data/{subfolder}/{surah:03d}{ayah:03d}.mp3`

use reqwest::Client;
use serde::Deserialize;

use super::models::{AudioLocator, Reciter, Source, everyayah_arabic_name};
use super::{ApiError, get_json_retry};

pub const BASE_URL: &str = "https://everyayah.com/data";
pub const RECITATIONS_URL: &str = "https://everyayah.com/data/recitations.js";

#[derive(Debug, Deserialize)]
struct EveryAyahEntry {
    subfolder: String,
    name: String,
    #[serde(default)]
    bitrate: Option<String>,
}

fn infer_style(name: &str) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    if lower.contains("mujawwad") {
        Some("mujawwad".to_owned())
    } else if lower.contains("muallim") || lower.contains("mu'allim") {
        Some("muallim".to_owned())
    } else if lower.contains("translation") || lower.contains("translated") {
        None
    } else {
        Some("murattal".to_owned())
    }
}

fn clean_name(name: &str) -> String {
    let cleaned = name.replace('_', " ");
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalize_bitrate(bitrate: &str) -> Option<String> {
    let lower = bitrate.trim().to_ascii_lowercase();
    if lower.is_empty() {
        None
    } else if lower.ends_with("kbps") {
        Some(lower)
    } else if lower.ends_with('k') {
        Some(format!("{lower}bps"))
    } else {
        Some(lower)
    }
}

/// Convert the JSON map (numeric keys `1`..`79` plus `ayahCount`) into
/// normalized EveryAyah reciters. Pure function for testability.
fn parse_recitations(body: &str) -> Result<Vec<Reciter>, String> {
    let value: serde_json::Value = serde_json::from_str(body).map_err(|error| error.to_string())?;
    let object = value
        .as_object()
        .ok_or_else(|| "expected a JSON object".to_owned())?;

    let mut entries: Vec<(u32, Reciter)> = Vec::new();
    for (key, value) in object {
        let Ok(number) = key.parse::<u32>() else {
            continue;
        };
        let entry: EveryAyahEntry = serde_json::from_value(value.clone())
            .map_err(|error| format!("reciter {key}: {error}"))?;
        let subfolder = entry.subfolder.trim().trim_matches('/').to_owned();
        let name = clean_name(&entry.name);
        if subfolder.is_empty() || name.is_empty() {
            continue;
        }
        let arabic_name = everyayah_arabic_name(&name, &subfolder).map(str::to_owned);
        let riwayah = if subfolder.to_ascii_lowercase().contains("warsh") {
            Some("ورش عن نافع".to_owned())
        } else {
            None
        };
        let reciter = Reciter {
            id: format!("everyayah:{number}"),
            name,
            arabic_name,
            source: Source::EveryAyah,
            style: infer_style(&entry.name),
            bitrate: entry.bitrate.as_deref().and_then(normalize_bitrate),
            riwayah,
            surahs: (1..=114).collect(),
            has_ayah_timings: false,
            locator: AudioLocator::AyahFiles {
                base_url: BASE_URL.to_owned(),
                subfolder,
            },
        };
        entries.push((number, reciter));
    }

    entries.sort_by(|a, b| {
        a.1.name
            .to_lowercase()
            .cmp(&b.1.name.to_lowercase())
            .then_with(|| a.0.cmp(&b.0))
    });
    Ok(entries.into_iter().map(|(_, reciter)| reciter).collect())
}

/// Fetch the EveryAyah reciter catalog.
pub async fn fetch_reciters(client: &Client) -> Result<Vec<Reciter>, ApiError> {
    let value: serde_json::Value = get_json_retry(client, RECITATIONS_URL).await?;
    let body = serde_json::to_string(&value).map_err(|error| ApiError::Decode {
        resource: RECITATIONS_URL.to_owned(),
        message: error.to_string(),
    })?;
    let reciters = parse_recitations(&body).map_err(|message| ApiError::Decode {
        resource: RECITATIONS_URL.to_owned(),
        message,
    })?;
    if reciters.is_empty() {
        return Err(ApiError::Decode {
            resource: RECITATIONS_URL.to_owned(),
            message: "the reciter list was empty".to_owned(),
        });
    }
    Ok(reciters)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "ayahCount": [7, 286],
        "15": {"subfolder": "Alafasy_128kbps", "name": "Alafasy", "bitrate": "128kbps"},
        "8": {"subfolder": "Abdurrahmaan_As-Sudais_192kbps", "name": "Abdurrahmaan As-Sudais", "bitrate": "192Kbps"},
        "32": {"subfolder": "Minshawy_Mujawwad_64kbps", "name": "Minshawy Mujawwad", "bitrate": "64kbps"},
        "45": {"subfolder": "English/Sahih_Intnl_Ibrahim_Walk_192kbps", "name": "(English) Translated by Sahih International Recited by Ibrahim Walk", "bitrate": "192kbps"}
    }"#;

    #[test]
    fn parses_numeric_entries_and_ignores_metadata_keys() {
        let reciters = parse_recitations(SAMPLE).unwrap();
        assert_eq!(reciters.len(), 4);
        let alafasy = reciters
            .iter()
            .find(|reciter| reciter.id == "everyayah:15")
            .expect("Alafasy entry");
        assert_eq!(alafasy.id, "everyayah:15");
        assert_eq!(alafasy.name, "Alafasy");
        assert_eq!(alafasy.style.as_deref(), Some("murattal"));
        assert_eq!(alafasy.bitrate.as_deref(), Some("128kbps"));
        assert_eq!(alafasy.surahs.len(), 114);
        assert!(!alafasy.has_ayah_timings);
        match &alafasy.locator {
            AudioLocator::AyahFiles { subfolder, .. } => assert_eq!(subfolder, "Alafasy_128kbps"),
            _ => panic!("expected ayah files locator"),
        }
    }

    #[test]
    fn infers_style_and_normalizes_bitrate() {
        let reciters = parse_recitations(SAMPLE).unwrap();
        let minshawy = reciters.iter().find(|r| r.id == "everyayah:32").unwrap();
        assert_eq!(minshawy.style.as_deref(), Some("mujawwad"));
        let sudais = reciters.iter().find(|r| r.id == "everyayah:8").unwrap();
        assert_eq!(sudais.bitrate.as_deref(), Some("192kbps"));
        let translated = reciters.iter().find(|r| r.id == "everyayah:45").unwrap();
        assert_eq!(translated.style, None);
        assert_eq!(translated.sidebar_tag(), "192k");
    }

    #[test]
    fn rejects_non_object_payload() {
        assert!(parse_recitations("[]").is_err());
        assert!(parse_recitations("not json").is_err());
    }
}
