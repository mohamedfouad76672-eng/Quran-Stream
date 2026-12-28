//! MP3Quran v4 provider: full-surah recitations, reciter names, and ayah timings.
//!
//! Endpoints used:
//! * `GET https://api.mp3quran.net/v4/recitations?all=true` — playable recitations
//! * `GET https://api.mp3quran.net/v4/reciters?all=true` — Arabic + Latin names
//! * `GET https://api.mp3quran.net/v4/recitations/{folder}/surahs/{n}/ayah-timings`

use std::collections::HashMap;

use reqwest::Client;
use serde::Deserialize;

use super::models::{AudioLocator, AyahTiming, Reciter, Source};
use super::{ApiError, get_json_retry};

pub const RECITATIONS_URL: &str = "https://api.mp3quran.net/v4/recitations?all=true";
pub const RECITERS_URL: &str = "https://api.mp3quran.net/v4/reciters?all=true";
const API_BASE: &str = "https://api.mp3quran.net/v4";

#[derive(Debug, Deserialize, Default)]
struct RecitationsEnvelope {
    #[serde(default)]
    data: Vec<V4Recitation>,
}

#[derive(Debug, Deserialize, Default)]
struct RecitersEnvelope {
    #[serde(default)]
    data: Vec<V4ReciterMeta>,
}

#[derive(Debug, Deserialize, Default)]
struct V4Recitation {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    reciter: V4ReciterRef,
    #[serde(default)]
    riwayahs: Vec<V4Riwayah>,
    #[serde(default)]
    code: String,
    #[serde(default)]
    style: Option<String>,
    #[serde(default)]
    has_ayah_timings: bool,
    #[serde(default)]
    coverage: Option<V4Coverage>,
    #[serde(default)]
    audio: V4Audio,
}

#[derive(Debug, Deserialize, Default)]
struct V4ReciterRef {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    code: String,
}

#[derive(Debug, Deserialize, Default)]
struct V4Riwayah {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct V4Coverage {
    #[serde(default)]
    surahs: Vec<u8>,
}

#[derive(Debug, Deserialize, Default)]
struct V4Audio {
    #[serde(default)]
    base: String,
    #[serde(default)]
    files: V4Files,
}

#[derive(Debug, Deserialize, Default)]
struct V4Files {
    #[serde(default)]
    original: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct V4ReciterMeta {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    name_latin: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TimingsEnvelope {
    data: TimingsData,
}

#[derive(Debug, Deserialize)]
struct TimingsData {
    #[serde(default)]
    ayahs: Vec<Vec<i64>>,
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn normalize_base(base: &str) -> Option<String> {
    let trimmed = base.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn normalize_pattern(pattern: Option<&str>) -> String {
    pattern
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("{surah:03d}.mp3")
        .to_owned()
}

/// Turn a raw v4 recitation into the unified model. Kept free of I/O so it
/// can be tested with representative fixtures.
fn normalize_recitation(recitation: V4Recitation, meta: Option<&V4ReciterMeta>) -> Option<Reciter> {
    let base_url = normalize_base(&recitation.audio.base)?;
    let pattern = normalize_pattern(recitation.audio.files.original.as_deref());

    let mut surahs = recitation
        .coverage
        .map(|coverage| coverage.surahs)
        .unwrap_or_default();
    surahs.retain(|surah| (1..=114).contains(surah));
    surahs.sort_unstable();
    surahs.dedup();
    if surahs.is_empty() {
        return None;
    }

    let arabic_name = meta
        .and_then(|meta| non_empty(&meta.name))
        .or_else(|| non_empty(&recitation.reciter.name));

    let latin_name = meta
        .and_then(|meta| meta.name_latin.as_deref())
        .and_then(non_empty);
    let fallback_code = if !recitation.reciter.code.is_empty() {
        recitation.reciter.code.as_str()
    } else {
        recitation.code.as_str()
    };
    let name = latin_name.unwrap_or_else(|| {
        if let Some(code) = non_empty(fallback_code) {
            // Display a slug as a readable fallback rather than leaving a blank row.
            code.split(['-', '_'])
                .filter(|part| !part.is_empty())
                .map(|part| {
                    let mut chars = part.chars();
                    match chars.next() {
                        Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
                        None => String::new(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        } else if let Some(arabic) = &arabic_name {
            arabic.clone()
        } else {
            format!("Recitation {}", recitation.id)
        }
    });

    let folder = non_empty(&recitation.code)
        .or_else(|| non_empty(&recitation.reciter.code).map(|code| format!("{code}/r1")))?;

    let style = recitation
        .style
        .as_deref()
        .and_then(non_empty)
        .map(|value| value.to_ascii_lowercase());

    let riwayah = recitation
        .riwayahs
        .iter()
        .filter_map(|riwayah| riwayah.name.as_deref().and_then(non_empty))
        .next();

    Some(Reciter {
        id: format!("mp3quran:{}", recitation.id),
        name,
        arabic_name,
        source: Source::Mp3Quran,
        style,
        bitrate: None,
        riwayah,
        surahs,
        has_ayah_timings: recitation.has_ayah_timings,
        locator: AudioLocator::SurahFiles {
            base_url,
            pattern,
            folder,
        },
    })
}

/// Fetch both v4 catalogs in parallel and merge them into unified reciters.
pub async fn fetch_reciters(client: &Client) -> Result<Vec<Reciter>, ApiError> {
    let (recitations, reciters) = tokio::join!(
        get_json_retry::<RecitationsEnvelope>(client, RECITATIONS_URL),
        get_json_retry::<RecitersEnvelope>(client, RECITERS_URL)
    );
    let recitations = recitations?;
    let reciters = reciters?;

    if recitations.data.is_empty() {
        return Err(ApiError::Decode {
            resource: RECITATIONS_URL.to_owned(),
            message: "the recitation catalog is empty".to_owned(),
        });
    }

    let meta_by_id: HashMap<i64, V4ReciterMeta> = reciters
        .data
        .into_iter()
        .map(|meta| (meta.id, meta))
        .collect();

    let mut unified = Vec::with_capacity(recitations.data.len());
    for recitation in recitations.data {
        let meta = meta_by_id.get(&recitation.reciter.id);
        if let Some(reciter) = normalize_recitation(recitation, meta) {
            unified.push(reciter);
        }
    }

    if unified.is_empty() {
        return Err(ApiError::Decode {
            resource: RECITATIONS_URL.to_owned(),
            message: "no recitations had a usable audio server and surah coverage".to_owned(),
        });
    }

    unified.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    unified.dedup_by(|a, b| a.id == b.id);
    Ok(unified)
}

/// Fetch ayah timings for one surah of an MP3Quran recitation.
pub async fn fetch_ayah_timings(
    client: &Client,
    reciter: &Reciter,
    surah: u8,
) -> Result<Vec<AyahTiming>, ApiError> {
    let folder = match &reciter.locator {
        AudioLocator::SurahFiles { folder, .. } => folder,
        _ => {
            return Err(ApiError::UnsupportedMode {
                reciter: reciter.name.clone(),
                requested: "ayah timings",
                supported: reciter.mode().label(),
            });
        }
    };
    if !(1..=114).contains(&surah) {
        return Err(ApiError::InvalidQuery(format!(
            "surah {surah} is out of range"
        )));
    }
    if !reciter.has_ayah_timings {
        return Err(ApiError::NoTimings);
    }

    let url = format!("{API_BASE}/recitations/{folder}/surahs/{surah}/ayah-timings");
    let envelope: TimingsEnvelope = get_json_retry(client, &url).await?;
    let mut timings: Vec<AyahTiming> = envelope
        .data
        .ayahs
        .into_iter()
        .filter_map(|entry| {
            if entry.len() < 3 {
                return None;
            }
            let ayah = i16::try_from(entry[0]).ok()?;
            let start_ms = u64::try_from(entry[1]).ok()?;
            let end_ms = u64::try_from(entry[2]).ok()?;
            if end_ms < start_ms {
                return None;
            }
            Some(AyahTiming {
                ayah,
                start_ms,
                end_ms,
            })
        })
        .collect();

    if timings.is_empty() {
        return Err(ApiError::NoTimings);
    }
    // The API returns playback order, which is also start-time order. Sorting
    // is stable so repeated ayahs keep their original order.
    timings.sort_by_key(|timing| timing.start_ms);
    Ok(timings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_recitation() -> V4Recitation {
        V4Recitation {
            id: 118,
            reciter: V4ReciterRef {
                id: 118,
                name: "مشاري راشد العفاسي".into(),
                code: "mishary-alafasy".into(),
            },
            riwayahs: vec![V4Riwayah {
                name: Some("حفص عن عاصم".into()),
            }],
            code: "mishary-alafasy/r1".into(),
            style: Some("murattal".into()),
            has_ayah_timings: true,
            coverage: Some(V4Coverage {
                surahs: (1..=114).collect(),
            }),
            audio: V4Audio {
                base: "https://server8.mp3quran.net/afs/".into(),
                files: V4Files {
                    original: Some("{surah:03d}.mp3".into()),
                },
            },
        }
    }

    #[test]
    fn normalizes_v4_recitation_with_latin_name() {
        let meta = V4ReciterMeta {
            id: 118,
            name: "مشاري راشد العفاسي".into(),
            name_latin: Some("Mishary Rashid Alafasy".into()),
        };
        let reciter = normalize_recitation(sample_recitation(), Some(&meta)).unwrap();
        assert_eq!(reciter.id, "mp3quran:118");
        assert_eq!(reciter.name, "Mishary Rashid Alafasy");
        assert_eq!(reciter.arabic_name.as_deref(), Some("مشاري راشد العفاسي"));
        assert_eq!(reciter.source, Source::Mp3Quran);
        assert_eq!(reciter.style.as_deref(), Some("murattal"));
        assert_eq!(reciter.riwayah.as_deref(), Some("حفص عن عاصم"));
        assert_eq!(reciter.surahs.len(), 114);
        assert!(reciter.has_ayah_timings);
        match reciter.locator {
            AudioLocator::SurahFiles {
                base_url,
                pattern,
                folder,
            } => {
                assert_eq!(base_url, "https://server8.mp3quran.net/afs");
                assert_eq!(pattern, "{surah:03d}.mp3");
                assert_eq!(folder, "mishary-alafasy/r1");
            }
            _ => panic!("expected surah files locator"),
        }
    }

    #[test]
    fn normalizes_partial_coverage_and_fallback_name() {
        let mut raw = sample_recitation();
        raw.coverage = Some(V4Coverage {
            surahs: vec![114, 2, 2, 0, 200, 1],
        });
        raw.audio.files.original = None;
        raw.style = None;
        let reciter = normalize_recitation(raw, None).unwrap();
        assert_eq!(reciter.surahs, vec![1, 2, 114]);
        assert_eq!(reciter.name, "Mishary Alafasy");
        assert!(!reciter.is_complete());
        assert_eq!(reciter.pretty_style(), None);
        match reciter.locator {
            AudioLocator::SurahFiles { pattern, .. } => assert_eq!(pattern, "{surah:03d}.mp3"),
            _ => panic!("expected surah files locator"),
        }
    }

    #[test]
    fn drops_recitations_without_audio_base() {
        let mut raw = sample_recitation();
        raw.audio.base.clear();
        assert!(normalize_recitation(raw, None).is_none());
    }
}
