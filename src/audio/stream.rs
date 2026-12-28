//! HTTP MP3 streaming for full-surah recitations.
//!
//! Nothing here buffers a whole surah. A dedicated download thread streams
//! `reqwest` body chunks into a small bounded channel (32 chunks of
//! backpressure). On the listener side a `symphonia` MP3 demuxer/decoder reads
//! that channel directly, so memory use stays flat whether the surah is 1 MB or
//! 120 MB.
//!
//! Seeking is implemented by restarting the request with a `Range` header.
//! Because MP3 frames are variable length, the byte offset is estimated from
//! the surah duration and then aligned forward to the next valid frame sync.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use futures_util::StreamExt;
use reqwest::header::{CONTENT_RANGE, CONTENT_TYPE, RANGE};
use reqwest::{Client, Response, StatusCode};
use symphonia::core::audio::{AudioBufferRef, SampleBuffer, SignalSpec};
use symphonia::core::codecs::{CODEC_TYPE_NULL, Decoder, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units;
use symphonia::default::{get_codecs, get_probe};

use rodio::source::{SeekError, Source};
use rodio::{ChannelCount, SampleRate};

use crate::api::{ApiError, MAX_RETRIES, build_streaming_http_client};
use crate::cache::DiskCache;

/// Bound on the download thread's lead over the decoder, in chunks.
const CHANNEL_CAPACITY: usize = 32;
/// Largest amount of data scanned for an MP3 frame sync after a ranged seek.
const MAX_ALIGN_SCAN: usize = 256 * 1024;

/// Optional destination for the downloaded bytes of a complete surah.
#[derive(Clone)]
pub struct CacheSink {
    pub cache: DiskCache,
    pub key: String,
    pub token: u64,
}

/// Everything needed to open one streaming source.
#[derive(Clone)]
pub struct StreamRequest {
    pub url: String,
    /// Position in the surah where playback should begin.
    pub start_ms: u64,
    /// Total duration of the surah, used to estimate a byte offset.
    pub duration_ms: Option<u64>,
    /// Total file size, when a previous response already told us.
    pub known_total_bytes: Option<u64>,
    /// Set only for full downloads from byte 0.
    pub cache: Option<CacheSink>,
    /// Shared flag that stops the download pump when the app no longer needs it.
    pub cancel: Arc<AtomicBool>,
}

/// A ready-to-play streaming MP3 decoder.
pub struct HttpMp3Source {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    buffer: SampleBuffer<f32>,
    spec: SignalSpec,
    current_span_offset: usize,
    total_duration: Option<Duration>,
}

/// Result of opening a stream, plus shared diagnostics.
pub struct OpenedStream {
    pub source: HttpMp3Source,
    pub total_bytes: Option<u64>,
    /// The download thread stores a message here if the connection fails
    /// after playback has already started.
    pub error_slot: Arc<Mutex<Option<String>>>,
}

#[derive(Debug, Clone)]
struct OpenMeta {
    requested_range: Option<u64>,
    stream_file_offset: u64,
    total_bytes: Option<u64>,
    discard: u64,
}

/// Open an HTTP MP3 stream. This function blocks until response headers have
/// arrived and (for ranged starts) an MP3 frame sync has been located, so it
/// must be called from a blocking thread, never from an async task or the UI
/// thread.
pub fn open_stream(req: StreamRequest) -> Result<OpenedStream, String> {
    let error_slot = Arc::new(Mutex::new(None));
    let cancel = req.cancel.clone();
    let (data_tx, data_rx) = sync_channel::<Result<Bytes, String>>(CHANNEL_CAPACITY);
    let (ready_tx, ready_rx) = sync_channel::<Result<OpenMeta, String>>(1);

    let pump_error = error_slot.clone();
    let pump_cancel = cancel.clone();
    std::thread::Builder::new()
        .name("quran-stream-pump".to_owned())
        .spawn(move || pump_thread(req, data_tx, ready_tx, pump_error, pump_cancel))
        .map_err(|error| {
            log::warn!("could not spawn audio pump: {error}");
            crate::ui::i18n::t("audio.stream.start_failed").to_owned()
        })?;

    let meta = match ready_rx.recv() {
        Ok(Ok(meta)) => meta,
        Ok(Err(message)) => return Err(message),
        Err(_) => return Err(crate::ui::i18n::t("audio.stream.stopped_before_start").to_owned()),
    };

    let abort = |cancel: &Arc<AtomicBool>| {
        cancel.store(true, Ordering::Relaxed);
    };

    // Bytes to drop when a server ignored our Range header and answered 200.
    let mut skip_remaining = meta.discard;
    let mut collected: Vec<u8> = Vec::new();
    while skip_remaining > 0 {
        match receive_chunk(&data_rx) {
            Ok(chunk) => {
                let len = chunk.len() as u64;
                if len <= skip_remaining {
                    skip_remaining -= len;
                } else {
                    collected.extend_from_slice(&chunk[skip_remaining as usize..]);
                    skip_remaining = 0;
                }
            }
            Err(message) => {
                abort(&cancel);
                return Err(message);
            }
        }
    }

    let ranged = meta.requested_range.is_some();
    let mut aligned = 0usize;
    if ranged {
        loop {
            if let Some(position) = find_frame_sync(&collected) {
                aligned = position;
                break;
            }
            if collected.len() >= MAX_ALIGN_SCAN {
                abort(&cancel);
                return Err(crate::ui::i18n::t("audio.stream.align_failed").to_owned());
            }
            match receive_chunk(&data_rx) {
                Ok(chunk) => collected.extend_from_slice(&chunk),
                Err(message) => {
                    abort(&cancel);
                    return Err(message);
                }
            }
        }
    }
    let prefix = if aligned > 0 {
        collected[aligned..].to_vec()
    } else {
        collected
    };

    let start_file_offset = meta
        .stream_file_offset
        .saturating_add(meta.discard)
        .saturating_add(aligned as u64);
    let len_hint = meta
        .total_bytes
        .map(|total| total.saturating_sub(start_file_offset));

    let media = ChannelSource {
        prefix,
        prefix_pos: 0,
        chunk: None,
        rx: Mutex::new(data_rx),
        len_hint,
        pos: 0,
        error_slot: error_slot.clone(),
    };

    match HttpMp3Source::new(media) {
        Ok(source) => Ok(OpenedStream {
            source,
            total_bytes: meta.total_bytes,
            error_slot,
        }),
        Err(error) => {
            abort(&cancel);
            log::warn!("could not parse audio stream: {error}");
            Err(crate::ui::i18n::t("audio.stream.decode_failed").to_owned())
        }
    }
}

fn receive_chunk(rx: &Receiver<Result<Bytes, String>>) -> Result<Bytes, String> {
    match rx.recv() {
        Ok(Ok(bytes)) => Ok(bytes),
        Ok(Err(message)) => Err(message),
        Err(_) => Err(crate::ui::i18n::t("audio.stream.ended_before_start").to_owned()),
    }
}

fn pump_thread(
    req: StreamRequest,
    data_tx: SyncSender<Result<Bytes, String>>,
    ready_tx: SyncSender<Result<OpenMeta, String>>,
    error_slot: Arc<Mutex<Option<String>>>,
    cancel: Arc<AtomicBool>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            log::warn!("could not start async runtime for audio pump: {error}");
            let _ = ready_tx.send(Err(
                crate::ui::i18n::t("audio.stream.start_failed").to_owned()
            ));
            return;
        }
    };

    runtime.block_on(async move {
        let client = build_streaming_http_client();

        // Work out the ranged start before asking for audio.
        let mut requested_range: Option<u64> = None;
        if req.start_ms > 0 {
            let total = match req.known_total_bytes.filter(|total| *total > 0) {
                Some(total) => total,
                None => match probe_total_bytes(&client, &req.url).await {
                    Ok(total) => total,
                    Err(message) => {
                        let _ = ready_tx.send(Err(message));
                        return;
                    }
                },
            };
            let Some(duration_ms) = req.duration_ms.filter(|duration| *duration > 0) else {
                let _ = ready_tx.send(Err(
                    crate::ui::i18n::t("audio.stream.seek_needs_duration").to_owned()
                ));
                return;
            };
            requested_range = Some(estimate_byte_offset(total, req.start_ms, duration_ms));
        }

        let response = match request_stream(&client, &req.url, requested_range).await {
            Ok(response) => response,
            Err(message) => {
                let _ = ready_tx.send(Err(message));
                return;
            }
        };
        let meta = match meta_from_response(&response, requested_range) {
            Ok(meta) => meta,
            Err(message) => {
                let _ = ready_tx.send(Err(message));
                return;
            }
        };

        if ready_tx.send(Ok(meta.clone())).is_err() {
            return;
        }

        // The disk cache only receives complete, un-ranged downloads from byte 0.
        let cache_sink = req
            .cache
            .clone()
            .filter(|_| meta.stream_file_offset == 0 && meta.discard == 0);
        let mut cache_state: Option<(DiskCache, String, PathBuf, File)> = None;
        if let Some(sink) = cache_sink
            && let Some(part_path) = sink.cache.part_path(&sink.key, sink.token)
        {
            if let Some(parent) = part_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Ok(file) = File::create(&part_path) {
                cache_state = Some((sink.cache, sink.key, part_path, file));
            }
        }

        let mut stream = response.bytes_stream();
        let mut received: u64 = 0;
        let mut ok = true;
        let mut consumer_alive = true;

        while let Some(item) = stream.next().await {
            if cancel.load(Ordering::Relaxed) {
                ok = false;
                break;
            }
            match item {
                Ok(bytes) => {
                    if bytes.is_empty() {
                        continue;
                    }
                    received = received.saturating_add(bytes.len() as u64);
                    if let Some((_, _, part_path, file)) = cache_state.as_mut()
                        && file.write_all(&bytes).is_err()
                    {
                        let part_path = part_path.clone();
                        cache_state = None;
                        let _ = fs::remove_file(part_path);
                    }
                    if consumer_alive && data_tx.send(Ok(bytes)).is_err() {
                        consumer_alive = false;
                        // Without a cache to fill there is no reason to keep downloading.
                        if cache_state.is_none() {
                            break;
                        }
                    }
                }
                Err(error) => {
                    ok = false;
                    let message = describe_stream_error(&error);
                    if let Ok(mut slot) = error_slot.lock() {
                        *slot = Some(message.clone());
                    }
                    if consumer_alive {
                        let _ = data_tx.send(Err(message));
                    }
                    break;
                }
            }
        }

        if let Some((cache, key, part_path, mut file)) = cache_state {
            let complete = ok
                && !cancel.load(Ordering::Relaxed)
                && match meta.total_bytes {
                    Some(total) => received == total,
                    None => true,
                };
            let _ = file.flush();
            drop(file);
            if complete && cache.enabled() {
                let _ = cache.finish_download(&key, &part_path);
            } else {
                let _ = fs::remove_file(&part_path);
            }
        }
    });
}

fn describe_stream_error(error: &reqwest::Error) -> String {
    use crate::ui::i18n;
    if error.is_timeout() {
        i18n::t("audio.stream.timeout").to_owned()
    } else {
        i18n::t("audio.stream.disconnected").to_owned()
    }
}

fn stream_api_error(url: &str, error: reqwest::Error) -> ApiError {
    let _ = url;
    use crate::ui::i18n;
    if error.is_timeout() {
        ApiError::Network(i18n::t("api.network.timeout").to_owned())
    } else if error.is_connect() {
        ApiError::Network(i18n::t("api.network.connect").to_owned())
    } else {
        ApiError::Network(i18n::t("api.network.failed").to_owned())
    }
}

async fn retry_stream<T, F, Fut>(mut operation: F) -> Result<T, ApiError>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, ApiError>>,
{
    let mut retries_used = 0u32;
    loop {
        match operation().await {
            Ok(value) => return Ok(value),
            Err(error) if error.retryable() && retries_used < MAX_RETRIES => {
                retries_used += 1;
                tokio::time::sleep(Duration::from_secs(1u64 << (retries_used - 1))).await;
            }
            Err(error) => return Err(error),
        }
    }
}

fn check_audio_content_type(response: &Response, url: &str) -> Result<(), ApiError> {
    if let Some(content_type) = response.headers().get(CONTENT_TYPE) {
        let content_type = content_type.to_str().unwrap_or("").to_ascii_lowercase();
        if content_type.starts_with("text/")
            || content_type.contains("json")
            || content_type.contains("html")
            || content_type.contains("xml")
        {
            return Err(ApiError::Decode {
                resource: url.to_owned(),
                message: format!("expected audio but received {content_type}"),
            });
        }
    }
    Ok(())
}

/// Ask for a single byte with `Range: bytes=0-0` to learn the full file size.
async fn probe_total_bytes(client: &Client, url: &str) -> Result<u64, String> {
    let result = retry_stream(|| async {
        let response = client
            .get(url)
            .header(RANGE, "bytes=0-0")
            .send()
            .await
            .map_err(|error| stream_api_error(url, error))?;
        let status = response.status();
        if status == StatusCode::PARTIAL_CONTENT {
            if let Some(total) = response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|value| value.to_str().ok())
                .and_then(parse_content_range)
                .and_then(|(_, _, total)| total)
            {
                return Ok(total);
            }
            return Err(ApiError::Decode {
                resource: url.to_owned(),
                message: "the range response did not include the file size".to_owned(),
            });
        }
        if status.is_success() {
            check_audio_content_type(&response, url)?;
            if let Some(length) = response.content_length().filter(|length| *length > 0) {
                return Ok(length);
            }
            return Err(ApiError::Decode {
                resource: url.to_owned(),
                message: "the audio response did not include its size".to_owned(),
            });
        }
        Err(ApiError::HttpStatus {
            status: status.as_u16(),
            url: url.to_owned(),
        })
    })
    .await;
    result.map_err(|error| error.user_message())
}

async fn request_stream(
    client: &Client,
    url: &str,
    range_start: Option<u64>,
) -> Result<Response, String> {
    let result = retry_stream(|| async {
        let mut builder = client.get(url).header(
            reqwest::header::ACCEPT,
            "audio/mpeg, audio/*;q=0.9, */*;q=0.5",
        );
        if let Some(start) = range_start {
            builder = builder.header(RANGE, format!("bytes={start}-"));
        }
        let response = builder
            .send()
            .await
            .map_err(|error| stream_api_error(url, error))?;
        let status = response.status();
        if status != StatusCode::OK && status != StatusCode::PARTIAL_CONTENT {
            return Err(ApiError::HttpStatus {
                status: status.as_u16(),
                url: url.to_owned(),
            });
        }
        check_audio_content_type(&response, url)?;
        Ok(response)
    })
    .await;
    result.map_err(|error| error.user_message())
}

fn meta_from_response(
    response: &Response,
    requested_range: Option<u64>,
) -> Result<OpenMeta, String> {
    let status = response.status();
    if status == StatusCode::PARTIAL_CONTENT {
        let (start, _end, total) = response
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(parse_content_range)
            .ok_or_else(|| crate::ui::i18n::t("audio.stream.incomplete_response").to_owned())?;
        let total_bytes = total.or_else(|| response.content_length().map(|length| length + start));
        Ok(OpenMeta {
            requested_range,
            stream_file_offset: start,
            total_bytes,
            discard: 0,
        })
    } else {
        // 200 OK. If we asked for a range the server ignored it, so the leading
        // bytes have to be dropped on our side.
        let total_bytes = response.content_length();
        let discard = match requested_range {
            Some(start) => {
                if total_bytes.is_some_and(|total| start >= total) {
                    return Err(crate::ui::i18n::t("audio.stream.too_small").to_owned());
                }
                start
            }
            None => 0,
        };
        Ok(OpenMeta {
            requested_range,
            stream_file_offset: 0,
            total_bytes,
            discard,
        })
    }
}

/// Parse `Content-Range: bytes 100-200/1234`. The total is `None` for `*`.
pub fn parse_content_range(value: &str) -> Option<(u64, u64, Option<u64>)> {
    let rest = value.trim().strip_prefix("bytes")?.trim_start();
    let (span, total) = rest.split_once('/')?;
    let (start, end) = span.trim().split_once('-')?;
    let start = start.trim().parse::<u64>().ok()?;
    let end = end.trim().parse::<u64>().ok()?;
    if end < start {
        return None;
    }
    let total = match total.trim() {
        "*" => None,
        other => Some(other.parse::<u64>().ok()?),
    };
    Some((start, end, total))
}

/// Estimate the byte offset for a time position in a constant-bitrate file.
pub fn estimate_byte_offset(total_bytes: u64, start_ms: u64, duration_ms: u64) -> u64 {
    if total_bytes <= 1 || duration_ms == 0 || start_ms == 0 {
        return 0;
    }
    let product = total_bytes as u128 * u128::from(start_ms.min(duration_ms));
    let offset = (product / u128::from(duration_ms)) as u64;
    offset.min(total_bytes - 1)
}

/// Length in bytes of an MPEG audio frame described by a 4-byte header.
/// Returns `None` for anything that is not a valid frame header.
pub fn mp3_frame_length(header: &[u8]) -> Option<usize> {
    if header.len() < 4 || header[0] != 0xFF || (header[1] & 0xE0) != 0xE0 {
        return None;
    }
    let version = (header[1] >> 3) & 0x03; // 0 = 2.5, 2 = 2, 3 = 1, 1 = reserved
    if version == 1 {
        return None;
    }
    let layer = (header[1] >> 1) & 0x03; // 1 = III, 2 = II, 3 = I
    if layer == 0 {
        return None;
    }
    let bitrate_index = (header[2] >> 4) & 0x0F;
    let sample_rate_index = (header[2] >> 2) & 0x03;
    if bitrate_index == 0 || bitrate_index == 15 || sample_rate_index == 3 {
        return None;
    }
    let padding = ((header[2] >> 1) & 0x01) as usize;
    let bitrate: u32 = match (layer, version) {
        (3, _) => [
            0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448, 0,
        ][bitrate_index as usize],
        (2, 3) => [
            0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 0,
        ][bitrate_index as usize],
        (_, 3) => [
            0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0,
        ][bitrate_index as usize],
        _ => [
            0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0,
        ][bitrate_index as usize],
    };
    if bitrate == 0 {
        return None;
    }
    let sample_rate: u32 = match version {
        3 => [44100, 48000, 32000][sample_rate_index as usize],
        2 => [22050, 24000, 16000][sample_rate_index as usize],
        _ => [11025, 12000, 8000][sample_rate_index as usize],
    };
    let length = match layer {
        3 => (12 * bitrate * 1000 / sample_rate + padding as u32) * 4,
        2 => 144 * bitrate * 1000 / sample_rate + padding as u32,
        _ => {
            let coefficient = if version == 3 { 144 } else { 72 };
            coefficient * bitrate * 1000 / sample_rate + padding as u32
        }
    } as usize;
    (24..=2881).contains(&length).then_some(length)
}

/// Find the first MP3 frame whose header is followed by another valid header
/// exactly one frame later. Requiring two consecutive headers avoids locking
/// onto random `0xFF 0xEx` bytes inside compressed audio data.
pub fn find_frame_sync(data: &[u8]) -> Option<usize> {
    if data.len() < 8 {
        return None;
    }
    for index in 0..=data.len() - 4 {
        let Some(length) = mp3_frame_length(&data[index..index + 4]) else {
            continue;
        };
        let next = index + length;
        if next + 4 <= data.len() {
            if mp3_frame_length(&data[next..next + 4]).is_some() {
                return Some(index);
            }
        } else if next == data.len() {
            // The next header has not arrived yet; the caller will read more
            // data and scan again, so a match right at the buffer edge is fine.
            return Some(index);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Blocking media source fed by the download thread
// ---------------------------------------------------------------------------

struct ChannelSource {
    prefix: Vec<u8>,
    prefix_pos: usize,
    chunk: Option<(Bytes, usize)>,
    rx: Mutex<Receiver<Result<Bytes, String>>>,
    len_hint: Option<u64>,
    pos: u64,
    #[allow(dead_code)]
    error_slot: Arc<Mutex<Option<String>>>,
}

impl Read for ChannelSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            if self.prefix_pos < self.prefix.len() {
                let count = (self.prefix.len() - self.prefix_pos).min(buf.len());
                buf[..count]
                    .copy_from_slice(&self.prefix[self.prefix_pos..self.prefix_pos + count]);
                self.prefix_pos += count;
                self.pos += count as u64;
                return Ok(count);
            }
            if let Some((chunk, offset)) = self.chunk.as_mut() {
                if *offset < chunk.len() {
                    let count = (chunk.len() - *offset).min(buf.len());
                    buf[..count].copy_from_slice(&chunk[*offset..*offset + count]);
                    *offset += count;
                    self.pos += count as u64;
                    return Ok(count);
                }
                self.chunk = None;
            }
            let next = {
                let guard = self
                    .rx
                    .lock()
                    .map_err(|_| io::Error::other("audio stream channel was poisoned"))?;
                guard.recv()
            };
            match next {
                Ok(Ok(bytes)) => {
                    if bytes.is_empty() {
                        continue;
                    }
                    self.chunk = Some((bytes, 0));
                }
                Ok(Err(message)) => return Err(io::Error::other(message)),
                Err(_) => return Ok(0),
            }
        }
    }
}

impl Seek for ChannelSource {
    fn seek(&mut self, _to: SeekFrom) -> io::Result<u64> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            crate::ui::i18n::t("audio.stream.seek_unsupported"),
        ))
    }
}

impl MediaSource for ChannelSource {
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        self.len_hint
    }
}

// ---------------------------------------------------------------------------
// Symphonia MP3 decoder exposed as a rodio Source
// ---------------------------------------------------------------------------

fn make_buffer(decoded: AudioBufferRef<'_>, spec: &SignalSpec) -> SampleBuffer<f32> {
    let duration = units::Duration::from(decoded.capacity() as u64);
    let mut buffer = SampleBuffer::<f32>::new(duration, *spec);
    buffer.copy_interleaved_ref(decoded);
    buffer
}

impl HttpMp3Source {
    fn new(media: ChannelSource) -> Result<Self, SymphoniaError> {
        let mss = MediaSourceStream::new(Box::new(media), Default::default());
        let mut hint = Hint::new();
        hint.with_extension("mp3");
        hint.mime_type("audio/mpeg");
        let format_opts = FormatOptions {
            enable_gapless: false,
            ..Default::default()
        };
        let metadata_opts = MetadataOptions::default();
        let mut probed = get_probe().format(&hint, mss, &format_opts, &metadata_opts)?;

        let (track_id, codec_params, total_duration) = {
            let format = &mut probed.format;
            let track = format
                .default_track()
                .or_else(|| {
                    format
                        .tracks()
                        .iter()
                        .find(|track| track.codec_params.codec != CODEC_TYPE_NULL)
                })
                .ok_or(SymphoniaError::Unsupported("no MP3 stream was found"))?;
            let total_duration: Option<Duration> = track
                .codec_params
                .time_base
                .zip(track.codec_params.n_frames)
                .map(|(base, frames)| base.calc_time(frames).into())
                .filter(|duration: &Duration| !duration.is_zero());
            (track.id, track.codec_params.clone(), total_duration)
        };

        let mut decoder = get_codecs().make(&codec_params, &DecoderOptions::default())?;
        let mut format = probed.format;

        let decoded = loop {
            let packet = match format.next_packet() {
                Ok(packet) => packet,
                Err(SymphoniaError::IoError(_)) => break decoder.last_decoded(),
                Err(error) => return Err(error),
            };
            if packet.track_id() != track_id {
                continue;
            }
            match decoder.decode(&packet) {
                Ok(decoded) => break decoded,
                Err(SymphoniaError::DecodeError(_)) => continue,
                Err(error) => return Err(error),
            }
        };

        let spec = decoded.spec().to_owned();
        let buffer = make_buffer(decoded, &spec);
        Ok(Self {
            format,
            decoder,
            buffer,
            spec,
            current_span_offset: 0,
            total_duration,
        })
    }
}

impl Iterator for HttpMp3Source {
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        if self.current_span_offset >= self.buffer.len() {
            let decoded = loop {
                let packet = self.format.next_packet().ok()?;
                let decoded = match self.decoder.decode(&packet) {
                    Ok(decoded) => decoded,
                    Err(SymphoniaError::DecodeError(_)) => continue,
                    Err(_) => return None,
                };
                if decoded.frames() > 0 {
                    break decoded;
                }
            };
            decoded.spec().clone_into(&mut self.spec);
            self.buffer = make_buffer(decoded, &self.spec);
            self.current_span_offset = 0;
        }
        let sample = *self.buffer.samples().get(self.current_span_offset)?;
        self.current_span_offset += 1;
        Some(sample)
    }
}

impl Source for HttpMp3Source {
    #[inline]
    fn current_span_len(&self) -> Option<usize> {
        Some(self.buffer.len())
    }

    #[inline]
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(self.spec.channels.count() as u16)
            .expect("MP3 audio has at least one channel")
    }

    #[inline]
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(self.spec.rate).expect("MP3 audio has a non-zero sample rate")
    }

    #[inline]
    fn total_duration(&self) -> Option<Duration> {
        self.total_duration
    }

    fn try_seek(&mut self, _pos: Duration) -> Result<(), SeekError> {
        Err(SeekError::NotSupported {
            underlying_source: "HttpMp3Source",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A silent MPEG-1 Layer III frame header, 128 kbps, 44.1 kHz, no padding:
    /// frame length = 144 * 128000 / 44100 = 417 bytes.
    const FRAME_HEADER: [u8; 4] = [0xFF, 0xFB, 0x90, 0x00];

    #[test]
    fn parses_frame_lengths() {
        assert_eq!(mp3_frame_length(&FRAME_HEADER), Some(417));
        // Padding bit adds one byte.
        assert_eq!(mp3_frame_length(&[0xFF, 0xFB, 0x92, 0x00]), Some(418));
        // MPEG-2 Layer III, 64 kbps, 22.05 kHz: 72 * 64000 / 22050 = 208.
        assert_eq!(mp3_frame_length(&[0xFF, 0xF3, 0x80, 0x00]), Some(208));
        // MPEG-1 Layer II, 128 kbps, 48 kHz: 144 * 128000 / 48000 = 384.
        assert_eq!(mp3_frame_length(&[0xFF, 0xFD, 0x84, 0x00]), Some(384));
        // Layer I, 128 kbps, 44.1 kHz: (12 * 128000 / 44100) * 4 = 136.
        assert_eq!(mp3_frame_length(&[0xFF, 0xFF, 0x40, 0x00]), Some(136));
        // Layer I, 288 kbps, 44.1 kHz: (12 * 288000 / 44100) * 4 = 312.
        assert_eq!(mp3_frame_length(&[0xFF, 0xFF, 0x90, 0x00]), Some(312));
    }

    #[test]
    fn rejects_invalid_headers() {
        assert_eq!(mp3_frame_length(&[0x00, 0x00, 0x00, 0x00]), None);
        assert_eq!(mp3_frame_length(&[0xFF, 0xEB, 0x90, 0x00]), None); // reserved version
        assert_eq!(mp3_frame_length(&[0xFF, 0xF9, 0x90, 0x00]), None); // reserved layer
        assert_eq!(mp3_frame_length(&[0xFF, 0xFB, 0xF0, 0x00]), None); // bad bitrate
        assert_eq!(mp3_frame_length(&[0xFF, 0xFB, 0x9C, 0x00]), None); // bad sample rate
        assert_eq!(mp3_frame_length(&[0xFF, 0xFB, 0x90]), None); // too short
    }

    #[test]
    fn finds_two_consecutive_frames_and_skips_false_syncs() {
        let mut data = vec![0xAAu8; 37];
        data.extend_from_slice(&[0xFF, 0xFB, 0x90]); // stray false sync bytes
        data.extend_from_slice(&[0x11u8; 20]);
        let start = data.len();
        data.extend_from_slice(&FRAME_HEADER);
        data.extend(std::iter::repeat_n(0u8, 417 - 4));
        data.extend_from_slice(&FRAME_HEADER);
        data.extend(std::iter::repeat_n(0u8, 417 - 4));
        assert_eq!(find_frame_sync(&data), Some(start));
    }

    #[test]
    fn alignment_requires_a_second_header_to_confirm() {
        let mut data = Vec::new();
        data.extend_from_slice(&[0x00, 0xFF, 0xFB, 0x90, 0x00]); // plausible but no successor
        data.extend(std::iter::repeat_n(0u8, 30));
        let start = data.len();
        data.extend_from_slice(&FRAME_HEADER);
        data.extend(std::iter::repeat_n(0u8, 417 - 4));
        data.extend_from_slice(&FRAME_HEADER);
        assert_eq!(find_frame_sync(&data), Some(start));
    }

    #[test]
    fn parses_content_range() {
        assert_eq!(
            parse_content_range("bytes 12345-67890/120641555"),
            Some((12345, 67890, Some(120641555)))
        );
        assert_eq!(parse_content_range("bytes 0-0/*"), Some((0, 0, None)));
        assert_eq!(parse_content_range("bytes */1200"), None);
        assert_eq!(parse_content_range("bytes 50-10/100"), None);
        assert_eq!(parse_content_range("items 0-10/100"), None);
    }

    #[test]
    fn estimates_byte_offsets_within_the_file() {
        assert_eq!(estimate_byte_offset(1000, 0, 10_000), 0);
        assert_eq!(estimate_byte_offset(1000, 5_000, 10_000), 500);
        assert_eq!(estimate_byte_offset(1000, 10_000, 10_000), 999);
        assert_eq!(estimate_byte_offset(1000, 99_000, 10_000), 999);
        assert_eq!(estimate_byte_offset(1000, 500, 0), 0);
        assert_eq!(estimate_byte_offset(1, 500, 1000), 0);
    }
}
