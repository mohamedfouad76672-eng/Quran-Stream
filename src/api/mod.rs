//! API provider abstraction, unified models, and audio URL resolution.

pub mod everyayah;
pub mod models;
pub mod mp3quran;
pub mod quran_text;
pub mod tafsir;

use std::future::Future;
use std::time::Duration;

use reqwest::header::{ACCEPT, CONTENT_TYPE, RANGE};
use reqwest::{Client, StatusCode};
use serde::de::DeserializeOwned;

pub use models::*;

pub const API_TIMEOUT: Duration = Duration::from_secs(10);
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub const USER_AGENT: &str = "QuranStream/2.0 (Windows; audio-first Quran recitation client)";
/// Number of retries after the initial attempt. Delays are 1s, 2s, and 4s.
pub const MAX_RETRIES: u32 = 3;

#[derive(Debug, Clone, thiserror::Error)]
pub enum ApiError {
    #[error("network error: {0}")]
    Network(String),
    #[error("HTTP {status} from {url}")]
    HttpStatus { status: u16, url: String },
    #[error("could not decode the response from {resource}: {message}")]
    Decode { resource: String, message: String },
    #[error("invalid audio query: {0}")]
    InvalidQuery(String),
    #[error("{reciter} only offers {supported}; {requested} was requested")]
    UnsupportedMode {
        reciter: String,
        requested: &'static str,
        supported: &'static str,
    },
    #[error("{reciter} does not have surah {surah}")]
    SurahUnavailable { reciter: String, surah: u8 },
    #[error("no ayah timings are published for this surah")]
    NoTimings,
    #[error("the source returned no playable audio")]
    NoAudio,
}

impl ApiError {
    pub(crate) fn from_reqwest(url: &str, error: reqwest::Error) -> Self {
        let _ = url;
        if error.is_timeout() {
            Self::Network(crate::ui::i18n::t("api.network.timeout").to_owned())
        } else if error.is_connect() {
            Self::Network(crate::ui::i18n::t("api.network.connect").to_owned())
        } else {
            let _ = error;
            Self::Network(crate::ui::i18n::t("api.network.failed").to_owned())
        }
    }

    /// Whether retrying the same request can reasonably succeed.
    pub fn retryable(&self) -> bool {
        match self {
            Self::Network(_) => true,
            Self::HttpStatus { status, .. } => {
                *status == 408 || *status == 425 || *status == 429 || *status >= 500
            }
            Self::Decode { .. }
            | Self::InvalidQuery(_)
            | Self::UnsupportedMode { .. }
            | Self::SurahUnavailable { .. }
            | Self::NoTimings
            | Self::NoAudio => false,
        }
    }

    /// Compact, non-technical message for inline UI.
    pub fn user_message(&self) -> String {
        use crate::ui::i18n;
        match self {
            Self::Network(_) => i18n::t("api.error.unreachable").to_owned(),
            Self::HttpStatus { status, .. } => i18n::t_args(
                "api.error.http_status",
                &[("status", &crate::ui::num(status))],
            ),
            Self::Decode { .. } => i18n::t("api.error.decode").to_owned(),
            Self::InvalidQuery(_) => i18n::t("api.error.invalid_query").to_owned(),
            Self::UnsupportedMode { .. } => i18n::t("api.error.unsupported_mode").to_owned(),
            Self::SurahUnavailable { surah, .. } => i18n::t_args(
                "api.error.surah_unavailable",
                &[("surah", &crate::ui::num(surah))],
            ),
            Self::NoTimings => i18n::t("api.error.no_timings").to_owned(),
            Self::NoAudio => i18n::t("api.error.no_audio").to_owned(),
        }
    }
}

/// Retry an async operation up to [`MAX_RETRIES`] times with exponential
/// backoff (1s, 2s, 4s). Only [`ApiError::retryable`] failures are retried.
pub async fn retry_async<T, F, Fut>(mut operation: F) -> Result<T, ApiError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, ApiError>>,
{
    let mut retries_used = 0u32;
    loop {
        match operation().await {
            Ok(value) => return Ok(value),
            Err(error) if error.retryable() && retries_used < MAX_RETRIES => {
                retries_used += 1;
                let delay = Duration::from_secs(1u64 << (retries_used - 1));
                tokio::time::sleep(delay).await;
            }
            Err(error) => return Err(error),
        }
    }
}

/// Build the shared async HTTP client. Uses the native Windows TLS stack via
/// `native-tls` to keep the portable binary small.
pub fn build_http_client() -> Client {
    Client::builder()
        .timeout(API_TIMEOUT)
        .connect_timeout(CONNECT_TIMEOUT)
        .tcp_nodelay(true)
        .pool_idle_timeout(Duration::from_secs(60))
        .user_agent(USER_AGENT)
        .build()
        .unwrap_or_else(|_| Client::new())
}

/// Client for long-lived audio streams: no total-request deadline (a full
/// surah can take minutes to transfer), only connect and per-read timeouts.
pub fn build_streaming_http_client() -> Client {
    Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(API_TIMEOUT)
        .tcp_nodelay(true)
        .pool_idle_timeout(Duration::from_secs(90))
        .user_agent(USER_AGENT)
        .build()
        .unwrap_or_else(|_| Client::new())
}

/// Client for explicit downloads: no overall request deadline (a full surah
/// can take minutes), only connect and per-read timeouts.
pub fn build_download_http_client() -> Client {
    Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(Duration::from_secs(60))
        .tcp_nodelay(true)
        .pool_idle_timeout(Duration::from_secs(90))
        .user_agent(USER_AGENT)
        .build()
        .unwrap_or_else(|_| Client::new())
}

pub async fn get_json_once<T: DeserializeOwned>(client: &Client, url: &str) -> Result<T, ApiError> {
    let response = client
        .get(url)
        .header(ACCEPT, "application/json")
        .send()
        .await
        .map_err(|error| ApiError::from_reqwest(url, error))?;
    let status = response.status();
    if !status.is_success() {
        return Err(ApiError::HttpStatus {
            status: status.as_u16(),
            url: url.to_owned(),
        });
    }
    let body = response
        .text()
        .await
        .map_err(|error| ApiError::from_reqwest(url, error))?;
    serde_json::from_str::<T>(&body).map_err(|error| ApiError::Decode {
        resource: url.to_owned(),
        message: error.to_string(),
    })
}

pub async fn get_json_retry<T: DeserializeOwned>(
    client: &Client,
    url: &str,
) -> Result<T, ApiError> {
    retry_async(|| async { get_json_once::<T>(client, url).await }).await
}

/// Fetch a small audio file (one ayah) with `Range: bytes=0-`, retrying
/// transient network/HTTP failures.
pub async fn fetch_audio_bytes(client: &Client, url: &str) -> Result<Vec<u8>, ApiError> {
    retry_async(|| async {
        let response = client
            .get(url)
            .header(RANGE, "bytes=0-")
            .send()
            .await
            .map_err(|error| ApiError::from_reqwest(url, error))?;
        let status = response.status();
        if status != StatusCode::OK && status != StatusCode::PARTIAL_CONTENT {
            return Err(ApiError::HttpStatus {
                status: status.as_u16(),
                url: url.to_owned(),
            });
        }
        if let Some(content_type) = response.headers().get(CONTENT_TYPE) {
            let content_type = content_type.to_str().unwrap_or("").to_ascii_lowercase();
            if content_type.starts_with("text/")
                || content_type.contains("json")
                || content_type.contains("html")
            {
                return Err(ApiError::Decode {
                    resource: url.to_owned(),
                    message: format!("expected audio but received {content_type}"),
                });
            }
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|error| ApiError::from_reqwest(url, error))?;
        if bytes.is_empty() {
            return Err(ApiError::NoAudio);
        }
        Ok(bytes.to_vec())
    })
    .await
}

/// Client for the public Quran audio APIs.
#[derive(Clone)]
pub struct ApiClient {
    pub client: Client,
}

impl Default for ApiClient {
    fn default() -> Self {
        Self::new()
    }
}

impl ApiClient {
    pub fn new() -> Self {
        Self {
            client: build_http_client(),
        }
    }

    /// Fetch and normalize the complete catalog of one provider.
    pub async fn fetch_source(&self, source: Source) -> Result<Vec<Reciter>, ApiError> {
        match source {
            Source::Mp3Quran => mp3quran::fetch_reciters(&self.client).await,
            Source::EveryAyah => everyayah::fetch_reciters(&self.client).await,
        }
    }

    /// Fetch ayah timings for a full-surah MP3Quran recitation.
    pub async fn fetch_timings(
        &self,
        reciter: &Reciter,
        surah: u8,
    ) -> Result<Vec<AyahTiming>, ApiError> {
        mp3quran::fetch_ayah_timings(&self.client, reciter, surah).await
    }

    /// Fetch one ayah MP3 from an already resolved URL.
    pub async fn fetch_ayah_audio(&self, url: &str) -> Result<Vec<u8>, ApiError> {
        fetch_audio_bytes(&self.client, url).await
    }

    /// Fetch Uthmani Quran text for a surah (cached locally after first fetch).
    pub async fn fetch_surah_text(
        &self,
        surah: u8,
        offline: bool,
    ) -> Result<quran_text::SurahText, ApiError> {
        quran_text::fetch_surah_text(&self.client, surah, offline).await
    }

    /// Fetch التفسير المختصر and معاني الكلمات for a single ayah (cached locally).
    pub async fn fetch_ayah_tafsir(
        &self,
        surah: u8,
        ayah: u16,
        offline: bool,
    ) -> Result<tafsir::AyahTafsirBundle, ApiError> {
        tafsir::fetch_ayah_tafsir(&self.client, surah, ayah, offline).await
    }

    /// Fetch a chosen Arabic tafsir book and معاني الكلمات for a single ayah.
    pub async fn fetch_ayah_tafsir_book(
        &self,
        surah: u8,
        ayah: u16,
        slug: &str,
        offline: bool,
    ) -> Result<tafsir::AyahTafsirBundle, ApiError> {
        tafsir::fetch_ayah_tafsir_book(&self.client, surah, ayah, slug, offline).await
    }
}
