//! Thin wrapper around rodio's output stream and player.
//!
//! The wrapper owns the OS sink and a single [`Player`] so the rest of the app
//! never has to deal with device handles. Every method is a no-op (or returns a
//! readable error) when no output device is available, so a machine without
//! speakers can still browse the catalog.

use std::f32::consts::TAU;
use std::fs::File;
use std::io::{BufReader, Cursor};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::cpal::{self, BufferSize};
use rodio::source::{SeekError, Source};
use rodio::{ChannelCount, Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, SampleRate};

/// Output buffer size in frames (about 46 ms at 44.1 kHz).
pub const BUFFER_FRAMES: u32 = 2048;

/// Number of frequency bands exposed to the audio visualizer.
pub const VISUALIZER_BANDS: usize = 24;
const ANALYSIS_WINDOW: usize = 256;

/// Snapshot of real-time audio energy and spectrum for the UI visualizer.
#[derive(Clone, Copy, Debug)]
pub struct VisualizerSnapshot {
    pub bands: [f32; VISUALIZER_BANDS],
    pub rms: f32,
    #[allow(dead_code)]
    pub peak: f32,
}

impl Default for VisualizerSnapshot {
    fn default() -> Self {
        Self {
            bands: [0.0; VISUALIZER_BANDS],
            rms: 0.0,
            peak: 0.0,
        }
    }
}

struct TapState {
    bands: [f32; VISUALIZER_BANDS],
    rms: f32,
    peak: f32,
    sample_rate: u32,
}

impl Default for TapState {
    fn default() -> Self {
        Self {
            bands: [0.0; VISUALIZER_BANDS],
            rms: 0.0,
            peak: 0.0,
            sample_rate: 44_100,
        }
    }
}

/// Shared meter updated directly from the decoded PCM stream.
#[derive(Clone, Default)]
pub struct AudioTap {
    state: Arc<Mutex<TapState>>,
}

impl AudioTap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn snapshot(&self, active: bool) -> VisualizerSnapshot {
        let mut state = match self.state.lock() {
            Ok(guard) => guard,
            Err(poison) => poison.into_inner(),
        };
        if !active {
            // Smooth decay when paused or stopped so bars settle gently.
            for b in &mut state.bands {
                *b *= 0.80;
                if *b < 0.005 {
                    *b = 0.0;
                }
            }
            state.rms *= 0.80;
            state.peak *= 0.80;
        }
        VisualizerSnapshot {
            bands: state.bands,
            rms: state.rms,
            peak: state.peak,
        }
    }

    pub fn clear(&self) {
        let mut state = match self.state.lock() {
            Ok(guard) => guard,
            Err(poison) => poison.into_inner(),
        };
        state.bands = [0.0; VISUALIZER_BANDS];
        state.rms = 0.0;
        state.peak = 0.0;
    }

    fn push_block(&self, samples: &[f32; ANALYSIS_WINDOW], sample_rate: u32) {
        let sr = sample_rate.max(8_000) as f32;
        let mut sum_sq = 0.0f32;
        let mut peak = 0.0f32;
        let mut windowed = [0.0f32; ANALYSIS_WINDOW];
        let denom = (ANALYSIS_WINDOW - 1) as f32;

        for (i, &s) in samples.iter().enumerate() {
            sum_sq += s * s;
            let a = s.abs();
            if a > peak {
                peak = a;
            }
            // Hann window reduces spectral leakage.
            let w = 0.5 * (1.0 - (TAU * i as f32 / denom).cos());
            windowed[i] = s * w;
        }
        let rms = (sum_sq / ANALYSIS_WINDOW as f32).sqrt().min(1.0);

        // Logarithmically spaced center frequencies covering voice formants &
        // overtones (100 Hz .. 7.5 kHz) — ideal for Quran recitation.
        let f_min = 100.0f32;
        let f_max = (sr * 0.42).clamp(3_000.0, 7_500.0);
        let ratio = f_max / f_min;
        let mut raw_bands = [0.0f32; VISUALIZER_BANDS];

        for (band, out) in raw_bands.iter_mut().enumerate() {
            let t = band as f32 / (VISUALIZER_BANDS - 1).max(1) as f32;
            let freq = f_min * ratio.powf(t);
            let omega = TAU * freq / sr;
            let coeff = 2.0 * omega.cos();
            // Goertzel filter for a single bin magnitude.
            let mut s0;
            let mut s1 = 0.0f32;
            let mut s2 = 0.0f32;
            for &x in &windowed {
                s0 = x + coeff * s1 - s2;
                s2 = s1;
                s1 = s0;
            }
            let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
            let mag = power.sqrt() / (ANALYSIS_WINDOW as f32 * 0.35);
            // Gentle perceptual tilt + dB-like compression for recitation dynamics.
            let tilt = 0.85 + 0.65 * t;
            let compressed = ((mag * tilt * 14.0).ln_1p() / 2.6).clamp(0.0, 1.0);
            *out = compressed;
        }

        let mut state = match self.state.lock() {
            Ok(guard) => guard,
            Err(poison) => poison.into_inner(),
        };
        state.sample_rate = sample_rate;
        state.rms = if rms > state.rms {
            state.rms * 0.4 + rms * 0.6
        } else {
            state.rms * 0.86 + rms * 0.14
        };
        state.peak = if peak > state.peak {
            peak.min(1.0)
        } else {
            state.peak * 0.90 + peak.min(1.0) * 0.10
        };
        for (dst, &src) in state.bands.iter_mut().zip(raw_bands.iter()) {
            // Fast attack, smooth release.
            *dst = if src > *dst {
                *dst * 0.35 + src * 0.65
            } else {
                *dst * 0.82 + src * 0.18
            };
        }
    }
}


/// Real-time loudness normalizer and clarity conditioner for Quran recitations.
///
/// * Gentle 1-pole high-pass filter (~60 Hz) removes DC offset and low-end rumble.
/// * Noise-gated RMS automatic gain control raises quiet recordings and attenuates
///   overly loud ones toward a consistent comfortable target (~-16 dBFS).
/// * Soft-knee peak limiter guarantees peaks never clip or distort.
struct LoudnessNormalizerSource<S> {
    inner: S,
    channels: usize,
    // Per-channel high-pass state (up to 8 channels; mono/stereo typical).
    hp_prev_x: [f32; 8],
    hp_prev_y: [f32; 8],
    hp_alpha: f32,
    chan_idx: usize,
    // Adaptive RMS envelope and smoothed gain.
    rms_sq: f32,
    gain: f32,
    rms_alpha: f32,
    attack_alpha: f32,
    release_alpha: f32,
}

impl<S: Source<Item = f32>> LoudnessNormalizerSource<S> {
    const TARGET_RMS: f32 = 0.16;
    const NOISE_GATE_RMS: f32 = 0.008;
    const MIN_GAIN: f32 = 0.35;
    const MAX_GAIN: f32 = 3.8;
    const LIMITER_KNEE: f32 = 0.82;
    const LIMITER_CEIL: f32 = 0.97;

    fn new(inner: S) -> Self {
        let channels = inner.channels().get().max(1) as usize;
        let sample_rate = inner.sample_rate().get().max(8_000) as f32;
        let fc = 60.0_f32;
        let rc = 1.0 / (TAU * fc);
        let dt = 1.0 / sample_rate;
        let hp_alpha = rc / (rc + dt);
        // RMS integration ~350 ms; faster attack (~60 ms) for loud spikes, gentle release (~600 ms).
        let rms_alpha = (-1.0 / (0.35 * sample_rate)).exp();
        let attack_alpha = (-1.0 / (0.06 * sample_rate)).exp();
        let release_alpha = (-1.0 / (0.60 * sample_rate)).exp();
        Self {
            inner,
            channels,
            hp_prev_x: [0.0; 8],
            hp_prev_y: [0.0; 8],
            hp_alpha,
            chan_idx: 0,
            rms_sq: Self::TARGET_RMS * Self::TARGET_RMS,
            gain: 1.0,
            rms_alpha,
            attack_alpha,
            release_alpha,
        }
    }

    #[inline]
    fn soft_limit(x: f32) -> f32 {
        let ax = x.abs();
        if ax <= Self::LIMITER_KNEE {
            x
        } else {
            let sign = if x >= 0.0 { 1.0 } else { -1.0 };
            let head = Self::LIMITER_CEIL - Self::LIMITER_KNEE;
            let excess = (ax - Self::LIMITER_KNEE) / head.max(0.001);
            sign * (Self::LIMITER_KNEE + head * excess.tanh())
        }
    }
}

impl<S: Source<Item = f32>> Iterator for LoudnessNormalizerSource<S> {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        let raw = self.inner.next()?;
        let ch = self.chan_idx.min(self.hp_prev_x.len() - 1);
        // 1) Gentle DC blocker / sub-rumble high-pass (~60 Hz).
        let y = self.hp_alpha * (self.hp_prev_y[ch] + raw - self.hp_prev_x[ch]);
        self.hp_prev_x[ch] = raw;
        self.hp_prev_y[ch] = y;

        // 2) Track RMS energy once per channel sample (slow envelope avoids pumping).
        let inst_sq = y * y;
        self.rms_sq = self.rms_alpha * self.rms_sq + (1.0 - self.rms_alpha) * inst_sq;
        self.chan_idx += 1;
        if self.chan_idx >= self.channels {
            self.chan_idx = 0;
            let rms = self.rms_sq.sqrt();
            if rms > Self::NOISE_GATE_RMS {
                let desired = (Self::TARGET_RMS / rms).clamp(Self::MIN_GAIN, Self::MAX_GAIN);
                let alpha = if desired < self.gain {
                    self.attack_alpha
                } else {
                    self.release_alpha
                };
                self.gain = alpha * self.gain + (1.0 - alpha) * desired;
            }
        }

        // 3) Apply smoothed gain + soft-knee peak limiter.
        Some(Self::soft_limit(y * self.gain))
    }
}

impl<S: Source<Item = f32>> Source for LoudnessNormalizerSource<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.hp_prev_x = [0.0; 8];
        self.hp_prev_y = [0.0; 8];
        self.chan_idx = 0;
        self.rms_sq = Self::TARGET_RMS * Self::TARGET_RMS;
        self.gain = 1.0;
        self.inner.try_seek(pos)
    }
}

/// Wraps a `rodio::Source` to feed real-time PCM samples into [`AudioTap`].
struct VisualizerSource<S> {
    inner: S,
    tap: AudioTap,
    channels: usize,
    sample_rate: u32,
    chan_idx: usize,
    frame_sum: f32,
    buf: [f32; ANALYSIS_WINDOW],
    buf_pos: usize,
}

impl<S: Source<Item = f32>> VisualizerSource<S> {
    fn new(inner: S, tap: AudioTap) -> Self {
        let channels = inner.channels().get().max(1) as usize;
        let sample_rate = inner.sample_rate().get().max(8_000);
        Self {
            inner,
            tap,
            channels,
            sample_rate,
            chan_idx: 0,
            frame_sum: 0.0,
            buf: [0.0; ANALYSIS_WINDOW],
            buf_pos: 0,
        }
    }
}

impl<S: Source<Item = f32>> Iterator for VisualizerSource<S> {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        let sample = self.inner.next()?;
        self.frame_sum += sample;
        self.chan_idx += 1;
        if self.chan_idx >= self.channels {
            let mono = self.frame_sum / self.channels as f32;
            self.frame_sum = 0.0;
            self.chan_idx = 0;
            self.buf[self.buf_pos] = mono;
            self.buf_pos += 1;
            if self.buf_pos >= ANALYSIS_WINDOW {
                self.tap.push_block(&self.buf, self.sample_rate);
                self.buf_pos = 0;
            }
        }
        Some(sample)
    }
}

impl<S: Source<Item = f32>> Source for VisualizerSource<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.buf_pos = 0;
        self.chan_idx = 0;
        self.frame_sum = 0.0;
        self.inner.try_seek(pos)
    }
}

/// Zero-dependency Hann-windowed overlap-add (OLA) time stretcher.
/// Changes playback tempo while keeping the reciter's pitch constant.
/// Bypasses straight through with zero overhead when speed == 1.0.
struct PitchPreservingSource<S> {
    inner: S,
    speed_bits: Arc<std::sync::atomic::AtomicU32>,
    channels: usize,
    frame_size: usize,
    hop_out: usize,
    window: Vec<f32>,
    input_frames: Vec<f32>,
    overlap_buf: Vec<f32>,
    output_buf: Vec<f32>,
    output_pos: usize,
    read_pos: f64,
    ended: bool,
}

impl<S: Source<Item = f32>> PitchPreservingSource<S> {
    fn new(inner: S, speed_bits: Arc<std::sync::atomic::AtomicU32>) -> Self {
        let channels = (inner.channels().get() as usize).max(1);
        let sample_rate = inner.sample_rate().get().max(8_000);
        // ~40ms analysis window with 50% overlap (smooth for speech/recitation).
        let frame_size = ((sample_rate as usize * 40) / 1000).max(256) & !1;
        let hop_out = frame_size / 2;
        let window: Vec<f32> = (0..frame_size)
            .map(|i| {
                0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / frame_size as f32).cos())
            })
            .collect();
        let overlap_buf = vec![0.0f32; frame_size * channels];
        Self {
            inner,
            speed_bits,
            channels,
            frame_size,
            hop_out,
            window,
            input_frames: Vec::with_capacity(frame_size * channels * 4),
            overlap_buf,
            output_buf: Vec::with_capacity(hop_out * channels),
            output_pos: 0,
            read_pos: 0.0,
            ended: false,
        }
    }

    fn current_speed(&self) -> f32 {
        f32::from_bits(self.speed_bits.load(std::sync::atomic::Ordering::Relaxed)).clamp(0.5, 2.0)
    }

    fn produce_hop(&mut self, speed: f32) -> bool {
        let ch = self.channels;
        let needed_frames = self.read_pos.floor() as usize + self.frame_size;
        let needed_samples = needed_frames * ch;
        while !self.ended && self.input_frames.len() < needed_samples {
            match self.inner.next() {
                Some(sample) => self.input_frames.push(sample),
                None => self.ended = true,
            }
        }
        let avail_frames = self.input_frames.len() / ch;
        let start_frame = self.read_pos.floor() as usize;
        if start_frame >= avail_frames {
            return false;
        }
        self.output_buf.clear();
        let hop_out = self.hop_out;
        let frame_size = self.frame_size;
        for i in 0..frame_size {
            let w = self.window[i];
            let src_frame = start_frame + i;
            for c in 0..ch {
                let s = if src_frame < avail_frames {
                    self.input_frames[src_frame * ch + c]
                } else {
                    0.0
                };
                self.overlap_buf[i * ch + c] += s * w;
            }
        }
        self.output_buf
            .extend_from_slice(&self.overlap_buf[..hop_out * ch]);
        self.overlap_buf.copy_within(hop_out * ch.., 0);
        for v in &mut self.overlap_buf[hop_out * ch..] {
            *v = 0.0;
        }
        self.output_pos = 0;

        self.read_pos += hop_out as f64 * speed as f64;
        let drop_frames = self.read_pos.floor() as usize;
        if drop_frames > frame_size * 2 {
            let drop_samples = drop_frames * ch;
            if drop_samples <= self.input_frames.len() {
                self.input_frames.drain(0..drop_samples);
                self.read_pos -= drop_frames as f64;
            }
        }
        true
    }
}

impl<S: Source<Item = f32>> Iterator for PitchPreservingSource<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let speed = self.current_speed();
        if (speed - 1.0).abs() < 0.01 && self.output_pos >= self.output_buf.len() {
            return self.inner.next();
        }
        if self.output_pos >= self.output_buf.len() && !self.produce_hop(speed) {
            return None;
        }
        let sample = self.output_buf[self.output_pos];
        self.output_pos += 1;
        Some(sample)
    }
}

impl<S: Source<Item = f32>> Source for PitchPreservingSource<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.input_frames.clear();
        self.output_buf.clear();
        self.overlap_buf.fill(0.0);
        self.output_pos = 0;
        self.read_pos = 0.0;
        self.ended = false;
        self.inner.try_seek(pos)
    }
}

/// One selectable Windows output endpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputDevice {
    pub name: String,
    pub is_default: bool,
}

fn device_name(device: &cpal::Device) -> Option<String> {
    device
        .description()
        .ok()
        .map(|description| description.name().trim().to_owned())
        .filter(|name| !name.is_empty())
}

/// Enumerate playback endpoints known to the default host. Never fails: an
/// empty list simply means the selector only offers "System default".
pub fn output_devices() -> Vec<OutputDevice> {
    let host = cpal::default_host();
    let default_name = host
        .default_output_device()
        .and_then(|device| device_name(&device));
    let mut devices = Vec::new();
    if let Ok(found) = host.output_devices() {
        for device in found {
            let Some(name) = device_name(&device) else {
                continue;
            };
            if devices
                .iter()
                .any(|existing: &OutputDevice| existing.name == name)
            {
                continue;
            }
            let is_default = default_name.as_deref() == Some(name.as_str());
            devices.push(OutputDevice { name, is_default });
        }
    }
    devices
}

fn open_sink(device_name: Option<&str>) -> Result<(MixerDeviceSink, Option<String>), String> {
    let host = cpal::default_host();
    let mut chosen: Option<(cpal::Device, Option<String>)> = None;

    if let Some(wanted) = device_name
        && let Ok(devices) = host.output_devices()
    {
        for device in devices {
            if device_name_of(&device).as_deref() == Some(wanted) {
                chosen = Some((device, Some(wanted.to_owned())));
                break;
            }
        }
    }
    let (device, resolved_name) = match chosen {
        Some(pair) => pair,
        None => {
            let device = host
                .default_output_device()
                .ok_or_else(|| crate::ui::i18n::t("audio.no_output_device").to_owned())?;
            let name = device_name_of(&device);
            (device, name)
        }
    };

    let sink = DeviceSinkBuilder::from_device(device)
        .map_err(|error| {
            log::warn!("could not open audio output device: {error}");
            crate::ui::i18n::t("audio.open_output_failed").to_owned()
        })?
        .with_buffer_size(BufferSize::Fixed(BUFFER_FRAMES))
        .with_error_callback(|error| {
            log::warn!("audio output stream error: {error}");
        })
        .open_sink_or_fallback()
        .map_err(|error| {
            log::warn!("could not start audio playback: {error}");
            crate::ui::i18n::t("audio.start_failed").to_owned()
        })?;
    let mut sink = sink;
    sink.log_on_drop(false);
    Ok((sink, resolved_name))
}

fn device_name_of(device: &cpal::Device) -> Option<String> {
    device_name(device)
}

/// Owns the OS audio sink and the single playback queue.
pub struct AudioPlayer {
    sink: Option<MixerDeviceSink>,
    player: Option<Player>,
    active_device: Option<String>,
    open_error: Option<String>,
    volume: f32,
    speed: f32,
    speed_bits: Arc<std::sync::atomic::AtomicU32>,
    track_duration: Option<Duration>,
    tap: AudioTap,
}

impl AudioPlayer {
    pub fn new(device_name: Option<&str>, volume: f32) -> Self {
        let mut player = Self {
            sink: None,
            player: None,
            active_device: None,
            open_error: None,
            volume: volume.clamp(0.0, 1.0),
            speed: 1.0,
            speed_bits: Arc::new(std::sync::atomic::AtomicU32::new(1.0f32.to_bits())),
            track_duration: None,
            tap: AudioTap::new(),
        };
        player.open(device_name);
        player
    }

    fn open(&mut self, device_name: Option<&str>) {
        match open_sink(device_name) {
            Ok((sink, name)) => {
                self.sink = Some(sink);
                self.active_device = name;
                self.open_error = None;
                self.player = None;
            }
            Err(message) => {
                self.sink = None;
                self.player = None;
                self.open_error = Some(message);
            }
        }
    }

    /// Switch output endpoints, mirroring the device that was actually opened.
    pub fn reconnect(&mut self, device_name: Option<&str>) {
        self.player = None;
        self.sink = None;
        self.track_duration = None;
        self.open(device_name);
    }

    pub fn open_error(&self) -> Option<&str> {
        self.open_error.as_deref()
    }

    fn ensure_player(&mut self) -> Option<&Player> {
        if self.player.is_none() {
            let sink = self.sink.as_ref()?;
            let player = Player::connect_new(sink.mixer());
            player.set_volume(self.volume);
            player.set_speed(1.0);
            self.player = Some(player);
        }
        self.player.as_ref()
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        if let Some(player) = &self.player {
            player.set_volume(self.volume);
        }
    }

    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed.clamp(0.5, 2.0);
        self.speed_bits
            .store(self.speed.to_bits(), std::sync::atomic::Ordering::Relaxed);
        // Keep rodio's hardware playback rate at 1.0 so pitch stays constant while
        // PitchPreservingSource performs overlap-add time-stretching.
        if let Some(player) = &self.player {
            player.set_speed(1.0);
        }
    }

    #[allow(dead_code)]
    pub fn speed(&self) -> f32 {
        self.speed
    }

    pub fn visualizer_snapshot(&self, active: bool) -> VisualizerSnapshot {
        self.tap.snapshot(active)
    }

    /// Replace whatever is playing with a new source and start it.
    /// Returns the source's reported duration when it has one.
    pub fn play_source<S>(&mut self, source: S) -> Result<Option<Duration>, String>
    where
        S: Source<Item = f32> + Send + 'static,
    {
        let duration = source.total_duration();
        let volume = self.volume;
        let speed_bits = self.speed_bits.clone();
        let tap = self.tap.clone();
        let error = self.open_error.clone();
        let Some(player) = self.ensure_player() else {
            return Err(
                error.unwrap_or_else(|| crate::ui::i18n::t("audio.no_output_available").to_owned())
            );
        };
        tap.clear();
        player.clear();
        let stretched = PitchPreservingSource::new(source, speed_bits);
        let balanced = LoudnessNormalizerSource::new(stretched);
        player.append(VisualizerSource::new(balanced, tap));
        player.set_volume(volume);
        player.set_speed(1.0);
        player.play();
        self.track_duration = duration;
        Ok(duration)
    }

    /// Decode an in-memory MP3 (one ayah) and play it.
    pub fn play_bytes(&mut self, bytes: Vec<u8>) -> Result<Option<Duration>, String> {
        let decoder = Decoder::new_mp3(Cursor::new(bytes)).map_err(|error| {
            log::warn!("could not decode ayah audio: {error}");
            crate::ui::i18n::t("audio.decode_ayah_failed").to_owned()
        })?;
        self.play_source(decoder)
    }

    /// Play a cached full-surah file, optionally seeking and/or limiting the
    /// clip to a timed ayah or range.
    pub fn play_cached_file(
        &mut self,
        path: &Path,
        start_ms: u64,
        limit_ms: Option<u64>,
    ) -> Result<Option<Duration>, String> {
        let file = File::open(path).map_err(|error| {
            log::warn!("could not open cached audio file: {error}");
            crate::ui::i18n::t("audio.open_cached_failed").to_owned()
        })?;
        let mut decoder = Decoder::new_mp3(BufReader::new(file)).map_err(|error| {
            log::warn!("could not decode cached surah: {error}");
            crate::ui::i18n::t("audio.decode_cached_failed").to_owned()
        })?;
        if start_ms > 0 {
            decoder
                .try_seek(Duration::from_millis(start_ms))
                .map_err(|error| {
                    log::warn!("could not seek cached surah: {error}");
                    crate::ui::i18n::t("audio.seek_cached_failed").to_owned()
                })?;
        }
        match limit_ms {
            Some(limit) => {
                self.play_source(decoder.take_duration(Duration::from_millis(limit.max(1))))
            }
            None => self.play_source(decoder),
        }
    }

    pub fn pause(&self) {
        if let Some(player) = &self.player {
            player.pause();
        }
    }

    pub fn resume(&self) {
        if let Some(player) = &self.player {
            player.play();
        }
    }

    /// Stop playback and release the current source.
    pub fn stop(&mut self) {
        if let Some(player) = &self.player {
            player.stop();
        }
        self.tap.clear();
        self.track_duration = None;
    }

    /// True when no source is loaded or the current source has ended.
    pub fn is_finished(&self) -> bool {
        match &self.player {
            Some(player) => player.empty(),
            None => true,
        }
    }

    pub fn position(&self) -> Duration {
        self.player
            .as_ref()
            .map(Player::get_pos)
            .unwrap_or(Duration::ZERO)
    }

    pub fn track_duration(&self) -> Option<Duration> {
        self.track_duration
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        if let Some(player) = self.player.take() {
            player.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playing_without_a_source_reports_finished() {
        let mut player = AudioPlayer::new(None, 0.5);
        // We do not assert on device availability (CI machines may have no
        // sound card), only on the device-independent bookkeeping.
        player.stop();
        assert_eq!(player.position(), Duration::ZERO);
        assert!(player.track_duration().is_none());
        player.set_volume(2.0);
        player.set_volume(-1.0);
        assert_eq!(player.volume, 0.0);
    }

    #[test]
    fn invalid_audio_bytes_produce_a_readable_error() {
        let mut player = AudioPlayer::new(None, 0.5);
        let result = player.play_bytes(b"not an mp3".to_vec());
        assert!(result.is_err());
    }
}
