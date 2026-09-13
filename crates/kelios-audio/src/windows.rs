//! Windows WASAPI audio backend and shared DSP.
//!
//! WASAPI system capture feeds the mixer directly. Microphone capture uses a
//! bounded queue and dedicated voice-processing worker before entering the
//! shared [`Mixer`]. Everything is normalized to 48 kHz float; the engine's
//! monotonic clock paces the mix and missing packets become silence.
//!
//! Device code is Windows-only; the [`Mixer`] and [`to_mono_48k`] converter
//! are pure and unit-tested on any platform.

use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use tracing::{info, warn};
use wasapi::{AudioCaptureClient, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};

/// Mix rate every source is converted to.
pub const MIX_RATE: u32 = 48_000;
/// One stereo frame on the shared 48 kHz media clock.
pub type StereoFrame = [f32; 2];
const VOICE_QUEUE_CAPACITY: usize = 8;

/// One user-facing voice chain rather than independent filters that can
/// conflict. Standard enables AI suppression and leveling; Studio adds
/// speech-focused EQ and compression.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VoiceProcessing {
    Off,
    #[default]
    Standard,
    Studio,
}

struct VoiceProcessor {
    mode: VoiceProcessing,
    denoiser: Option<Box<nnnoiseless::DenoiseState<'static>>>,
    input: VecDeque<f32>,
    primed: bool,
    level_gain: f32,
    high_pass_input: f32,
    high_pass_output: f32,
    presence_low: f32,
    compressor_envelope: f32,
    compressor_gain: f32,
}

impl VoiceProcessor {
    fn new(mode: VoiceProcessing) -> Self {
        Self {
            mode,
            denoiser: (mode != VoiceProcessing::Off).then(nnnoiseless::DenoiseState::new),
            input: VecDeque::with_capacity(nnnoiseless::DenoiseState::FRAME_SIZE * 2),
            primed: false,
            level_gain: 1.0,
            high_pass_input: 0.0,
            high_pass_output: 0.0,
            presence_low: 0.0,
            compressor_envelope: 0.0,
            compressor_gain: 1.0,
        }
    }

    fn reset(&mut self) {
        *self = Self::new(self.mode);
    }

    fn process(&mut self, frames: &[StereoFrame]) -> Vec<StereoFrame> {
        if self.mode == VoiceProcessing::Off {
            return frames.to_vec();
        }
        self.input.extend(frames.iter().map(|frame| frame[0]));
        let frame_size = nnnoiseless::DenoiseState::FRAME_SIZE;
        let mut output = Vec::with_capacity(frames.len());
        while self.input.len() >= frame_size {
            let input = self
                .input
                .drain(..frame_size)
                .map(|sample| sample * 32_768.0)
                .collect::<Vec<_>>();
            let mut clean = vec![0.0f32; frame_size];
            let vad = self
                .denoiser
                .as_mut()
                .expect("enabled voice processing has a denoiser")
                .process_frame(&mut clean, &input);
            for sample in &mut clean {
                *sample = (*sample / 32_768.0).clamp(-1.0, 1.0);
            }
            // RNNoise's first synthesized frame has no preceding context.
            // Replace that warm-up artifact with equal-duration silence so
            // the media timeline never becomes shorter.
            if !self.primed {
                clean.fill(0.0);
                self.primed = true;
            }
            self.apply_leveling(&mut clean, vad);
            if self.mode == VoiceProcessing::Studio {
                self.apply_studio_enhancement(&mut clean);
            }
            output.extend(clean.into_iter().map(|sample| [sample, sample]));
        }
        output
    }

    fn apply_leveling(&mut self, samples: &mut [f32], vad: f32) {
        let rms = (samples.iter().map(|sample| sample * sample).sum::<f32>()
            / samples.len().max(1) as f32)
            .sqrt();
        // Adapt only while speech is likely present. This prevents silence
        // and residual room noise from being amplified between sentences.
        if vad >= 0.45 && rms > 0.003 {
            let desired = (0.10 / rms).clamp(0.5, 4.0);
            let smoothing = if desired < self.level_gain {
                0.35
            } else {
                0.035
            };
            self.level_gain += (desired - self.level_gain) * smoothing;
        } else {
            self.level_gain += (1.0 - self.level_gain) * 0.005;
        }
        for sample in samples {
            *sample = (*sample * self.level_gain).clamp(-0.98, 0.98);
        }
    }

    fn apply_studio_enhancement(&mut self, samples: &mut [f32]) {
        // 80 Hz one-pole high-pass removes desk/handling rumble. A gentle
        // presence shelf improves intelligibility, followed by a transparent
        // speech compressor and final safety limiter.
        const HIGH_PASS_ALPHA: f32 = 0.9896;
        const PRESENCE_ALPHA: f32 = 0.3659;
        const THRESHOLD: f32 = 0.18;
        for sample in samples {
            let high_pass =
                HIGH_PASS_ALPHA * (self.high_pass_output + *sample - self.high_pass_input);
            self.high_pass_input = *sample;
            self.high_pass_output = high_pass;
            self.presence_low += PRESENCE_ALPHA * (high_pass - self.presence_low);
            let enhanced = high_pass + 0.10 * (high_pass - self.presence_low);

            let level = enhanced.abs();
            let envelope_coefficient = if level > self.compressor_envelope {
                0.20
            } else {
                0.01
            };
            self.compressor_envelope += (level - self.compressor_envelope) * envelope_coefficient;
            let desired_gain = if self.compressor_envelope > THRESHOLD {
                let compressed = THRESHOLD + (self.compressor_envelope - THRESHOLD) / 3.0;
                compressed / self.compressor_envelope
            } else {
                1.0
            };
            let gain_coefficient = if desired_gain < self.compressor_gain {
                0.20
            } else {
                0.01
            };
            self.compressor_gain += (desired_gain - self.compressor_gain) * gain_coefficient;
            *sample = (enhanced * self.compressor_gain).clamp(-0.98, 0.98);
        }
    }
}
/// If a source exceeds 250 ms of queued audio, catch it up to 100 ms. This
/// absorbs normal scheduling jitter without allowing device-clock drift to
/// become noticeable A/V latency.
const MAX_QUEUED_FRAMES: usize = MIX_RATE as usize / 4;
const RECOVERY_QUEUED_FRAMES: usize = MIX_RATE as usize / 10;
/// Lock-free audio level shared between native capture and the UI. Keeping the
/// last update time prevents a meter from freezing when a quiet device stops
/// delivering packets altogether.
pub struct AudioLevel {
    value: AtomicU32,
    updated_ms: AtomicU64,
}

impl AudioLevel {
    fn store(&self, bits: u32, ordering: Ordering) {
        self.updated_ms.store(level_clock_ms(), ordering);
        self.value.store(bits, ordering);
    }
}

pub type SharedLevel = Arc<AudioLevel>;

const LEVEL_RELEASE_PER_10_MS: f32 = 0.90;
const LEVEL_SILENCE_FLOOR: f32 = 0.001;

fn level_clock_ms() -> u64 {
    static STARTED: OnceLock<Instant> = OnceLock::new();
    STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64
}

pub fn shared_level() -> SharedLevel {
    Arc::new(AudioLevel {
        value: AtomicU32::new(0.0f32.to_bits()),
        updated_ms: AtomicU64::new(level_clock_ms()),
    })
}

pub fn load_level(level: &SharedLevel) -> f32 {
    let value = f32::from_bits(level.value.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    let elapsed_ms = level_clock_ms().saturating_sub(level.updated_ms.load(Ordering::Relaxed));
    decayed_level(value, elapsed_ms)
}

fn decayed_level(value: f32, elapsed_ms: u64) -> f32 {
    let displayed = value * LEVEL_RELEASE_PER_10_MS.powf(elapsed_ms as f32 / 10.0);
    if displayed <= LEVEL_SILENCE_FLOOR {
        0.0
    } else {
        displayed
    }
}

fn update_level(level: &SharedLevel, peak: f32) {
    let peak = if peak.is_finite() {
        peak.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let previous = load_level(level);
    // Fast attack and a short visual decay prevent the UI meter flickering
    // between the 10 ms WASAPI packets.
    let displayed = if peak >= previous {
        peak
    } else {
        peak.max(previous * LEVEL_RELEASE_PER_10_MS)
    };
    let displayed = if displayed <= LEVEL_SILENCE_FLOOR {
        0.0
    } else {
        displayed
    };
    level.store(displayed.to_bits(), Ordering::Relaxed);
}

// ---------------------------------------------------------------------------
// Pure DSP: converter + mixer (unit-tested, platform-independent).
// ---------------------------------------------------------------------------

fn decode_sample(raw: &[u8], offset: usize, kind: SampleType, bits: u16) -> Option<f32> {
    let bps = (bits / 8) as usize;
    if bps == 0 || offset.checked_add(bps)? > raw.len() {
        return None;
    }
    let value = match (kind, bits) {
        (SampleType::Float, 32) => f32::from_le_bytes(raw[offset..offset + 4].try_into().ok()?),
        (SampleType::Int, 16) => {
            i16::from_le_bytes(raw[offset..offset + 2].try_into().ok()?) as f32 / 32_768.0
        }
        (SampleType::Int, 24) => {
            let n = i32::from_le_bytes([raw[offset], raw[offset + 1], raw[offset + 2], 0]);
            ((n << 8) >> 8) as f32 / 8_388_608.0
        }
        (SampleType::Int, 32) => {
            i32::from_le_bytes(raw[offset..offset + 4].try_into().ok()?) as f32 / 2_147_483_648.0
        }
        _ => return None,
    };
    Some(if value.is_finite() {
        value.clamp(-1.0, 1.0)
    } else {
        0.0
    })
}

/// Stateful PCM converter. System audio preserves stereo; microphone input is
/// intentionally centered. Resampling phase carries across WASAPI packets so
/// non-48-kHz fallback formats cannot accumulate a per-packet timing error.
struct PcmConverter {
    channels: usize,
    rate: u32,
    kind: SampleType,
    bits: u16,
    preserve_stereo: bool,
    previous: Option<StereoFrame>,
    phase: f64,
}

impl PcmConverter {
    fn new(channels: u16, rate: u32, kind: SampleType, bits: u16, preserve_stereo: bool) -> Self {
        Self {
            channels: channels.max(1) as usize,
            rate: rate.max(1),
            kind,
            bits,
            preserve_stereo,
            previous: None,
            phase: 0.0,
        }
    }

    fn convert(&mut self, raw: &[u8]) -> Vec<StereoFrame> {
        let bytes_per_sample = (self.bits / 8) as usize;
        let block = bytes_per_sample.saturating_mul(self.channels);
        if block == 0 || raw.len() < block {
            return Vec::new();
        }
        let mut decoded = Vec::with_capacity(raw.len() / block + 1);
        for frame in raw.chunks_exact(block) {
            let sample = |channel: usize| {
                decode_sample(
                    frame,
                    channel.min(self.channels - 1) * bytes_per_sample,
                    self.kind,
                    self.bits,
                )
            };
            let stereo = if self.preserve_stereo {
                match (sample(0), sample(1)) {
                    (Some(left), Some(right)) => [left, right],
                    (Some(mono), None) => [mono, mono],
                    _ => return Vec::new(),
                }
            } else {
                let mut sum = 0.0;
                for channel in 0..self.channels {
                    let Some(value) = sample(channel) else {
                        return Vec::new();
                    };
                    sum += value;
                }
                let mono = (sum / self.channels as f32).clamp(-1.0, 1.0);
                [mono, mono]
            };
            decoded.push(stereo);
        }
        if self.rate == MIX_RATE {
            return decoded;
        }
        if let Some(previous) = self.previous {
            decoded.insert(0, previous);
        }
        if decoded.len() < 2 {
            self.previous = decoded.last().copied();
            return Vec::new();
        }
        let step = self.rate as f64 / MIX_RATE as f64;
        let mut position = self.phase;
        let end = (decoded.len() - 1) as f64;
        let mut output = Vec::with_capacity((decoded.len() as f64 / step).ceil() as usize);
        while position < end {
            let a = position.floor() as usize;
            let b = (a + 1).min(decoded.len() - 1);
            let fraction = (position - a as f64) as f32;
            output.push([
                decoded[a][0] + (decoded[b][0] - decoded[a][0]) * fraction,
                decoded[a][1] + (decoded[b][1] - decoded[a][1]) * fraction,
            ]);
            position += step;
        }
        self.phase = position - end;
        self.previous = decoded.last().copied();
        output
    }
}

/// Compatibility helper used by DSP tests and diagnostics.
pub fn to_mono_48k(raw: &[u8], channels: u16, rate: u32, kind: SampleType, bits: u16) -> Vec<f32> {
    PcmConverter::new(channels, rate, kind, bits, false)
        .convert(raw)
        .into_iter()
        .map(|frame| frame[0])
        .collect()
}

/// Wall-clock-paced mic/system mixer (mono 48 kHz float, not thread-safe —
/// share behind a `Mutex`).
pub struct Mixer {
    sys: VecDeque<StereoFrame>,
    mic: VecDeque<StereoFrame>,
    system_enabled: bool,
    mic_enabled: bool,
    system_gain: f32,
    mic_gain: f32,
    limiter_gain: f32,
    sys_received: u64,
    mic_received: u64,
}

impl Mixer {
    pub fn new(system_enabled: bool, mic_enabled: bool) -> Self {
        Self {
            sys: VecDeque::new(),
            mic: VecDeque::new(),
            system_enabled,
            mic_enabled,
            system_gain: 1.0,
            mic_gain: 1.0,
            limiter_gain: 1.0,
            sys_received: 0,
            mic_received: 0,
        }
    }

    pub fn set_input_gains(&mut self, system_gain: f32, mic_gain: f32) {
        self.system_gain = system_gain.clamp(0.0, 2.0);
        self.mic_gain = mic_gain.clamp(0.0, 2.0);
    }

    pub fn push_sys(&mut self, samples: &[StereoFrame]) {
        self.sys_received = self.sys_received.saturating_add(samples.len() as u64);
        push_capped_scaled(&mut self.sys, samples, self.system_gain);
    }

    pub fn push_mic(&mut self, samples: &[StereoFrame]) {
        if self.mic_enabled {
            self.mic_received = self.mic_received.saturating_add(samples.len() as u64);
            push_capped_scaled(&mut self.mic, samples, self.mic_gain);
        }
    }

    /// Pops exactly `frames` mixed samples. Missing packets become silence;
    /// the engine's wall clock, not either physical device, owns A/V timing.
    pub fn pop_mixed(&mut self, frames: usize) -> Option<Vec<StereoFrame>> {
        if !self.system_enabled && !self.mic_enabled {
            return None;
        }
        let mut out = Vec::with_capacity(frames);
        for _ in 0..frames {
            let system = if self.system_enabled {
                self.sys.pop_front().unwrap_or([0.0; 2])
            } else {
                [0.0; 2]
            };
            let mic = if self.mic_enabled {
                self.mic.pop_front().unwrap_or([0.0; 2])
            } else {
                [0.0; 2]
            };
            let mixed = match (self.system_enabled, self.mic_enabled) {
                (true, true) => [system[0] + mic[0], system[1] + mic[1]],
                (true, false) => system,
                (false, true) => mic,
                (false, false) => [0.0; 2],
            };
            out.push(mixed);
        }
        // Block look-ahead limiter: immediate attack prevents clipping while
        // the gradual release avoids gain pumping after a loud overlap.
        let peak = out
            .iter()
            .flat_map(|frame| frame.iter())
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        let target = if peak > 0.98 { 0.98 / peak } else { 1.0 };
        self.limiter_gain = self.limiter_gain.min(target);
        for frame in &mut out {
            frame[0] = (frame[0] * self.limiter_gain).clamp(-1.0, 1.0);
            frame[1] = (frame[1] * self.limiter_gain).clamp(-1.0, 1.0);
        }
        self.limiter_gain = (self.limiter_gain + 0.02).min(1.0);
        Some(out)
    }

    /// Pops synchronized, unmixed system and microphone stems. Both vectors
    /// always contain exactly `frames` samples; unavailable device packets are
    /// represented by silence so every exported track shares one timeline.
    pub fn pop_stems(&mut self, frames: usize) -> Option<(Vec<StereoFrame>, Vec<StereoFrame>)> {
        if !self.system_enabled && !self.mic_enabled {
            return None;
        }
        let mut system = Vec::with_capacity(frames);
        let mut mic = Vec::with_capacity(frames);
        for _ in 0..frames {
            system.push(if self.system_enabled {
                self.sys.pop_front().unwrap_or([0.0; 2])
            } else {
                [0.0; 2]
            });
            mic.push(if self.mic_enabled {
                self.mic.pop_front().unwrap_or([0.0; 2])
            } else {
                [0.0; 2]
            });
        }
        Some((system, mic))
    }

    /// Buffered (unmixed) sample count, for diagnostics.
    pub fn buffered(&self) -> (usize, usize) {
        (self.sys.len(), self.mic.len())
    }

    /// Total real device frames received, excluding writer-generated silence.
    pub fn received(&self) -> (u64, u64) {
        (self.sys_received, self.mic_received)
    }

    /// Drops buffered device packets. Used at a recording pause boundary so
    /// pre-pause audio can never leak into the resumed timeline.
    pub fn clear_queued(&mut self) {
        self.sys.clear();
        self.mic.clear();
    }
}

// ---------------------------------------------------------------------------
// Device capture (Windows/WASAPI).
// ---------------------------------------------------------------------------

/// Which sources to capture. `None` device IDs mean the Windows default
/// for that direction; stale IDs fall back to the default, never an error.
#[derive(Debug, Clone, Default)]
pub struct AudioSources {
    pub system: bool,
    pub mic: bool,
    pub system_device: Option<String>,
    pub mic_device: Option<String>,
    pub voice_processing: VoiceProcessing,
}

/// A selectable audio endpoint.
#[derive(Debug, Clone)]
pub struct AudioDevice {
    /// Stable endpoint ID for capture selection.
    pub id: String,
    /// Human label, e.g. "Speakers (Wuzhi Audio)".
    pub name: String,
}

/// Lists active render (speakers) and capture (mic) endpoints.
///
/// Never fails: unavailable enumeration yields empty vecs and the UI
/// falls back to a "System default" choice.
pub fn list_devices() -> (Vec<AudioDevice>, Vec<AudioDevice>) {
    // Queries need COM on this thread; harmless when already initialized.
    let _ = wasapi::initialize_mta();
    (
        endpoints(&Direction::Render),
        endpoints(&Direction::Capture),
    )
}

fn endpoints(direction: &Direction) -> Vec<AudioDevice> {
    let enumerator = match DeviceEnumerator::new() {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };
    let collection = match enumerator.get_device_collection(direction) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let count = collection.get_nbr_devices().unwrap_or(0);
    let mut out = Vec::new();
    for i in 0..count {
        let device = match collection.get_device_at_index(i) {
            Ok(d) => d,
            Err(_) => continue,
        };
        match (device.get_id(), device.get_friendlyname()) {
            (Ok(id), Ok(name)) => out.push(AudioDevice { id, name }),
            _ => continue,
        }
    }
    out
}

/// Samples the microphone for `millis` ms and returns the peak level
/// 0.0–1.0 (0 on any failure: no device, busy, unsupported format).
///
/// Blocking, single-threaded, self-contained: opens the endpoint (default
/// or explicit ID with default fallback), captures, stops. Shared-mode
/// capture coexists with an in-progress recording, so the settings meter
/// stays live while recording too.
pub fn sample_input_level(device_id: Option<&str>, millis: u64) -> f32 {
    // COM on this thread; harmless when already initialized.
    let _ = wasapi::initialize_mta();
    let level = sample_inner(device_id, millis);
    level.unwrap_or(0.0).clamp(0.0, 1.0)
}

fn sample_inner(device_id: Option<&str>, millis: u64) -> anyhow::Result<f32> {
    use anyhow::Context;
    let enumerator = DeviceEnumerator::new().context("no audio device enumerator")?;
    let device = match device_id.filter(|s| !s.is_empty()) {
        Some(id) => enumerator
            .get_device(id)
            .or_else(|_| enumerator.get_default_device(&Direction::Capture))?,
        None => enumerator.get_default_device(&Direction::Capture)?,
    };
    let mut client = device.get_iaudioclient().context("no audio client")?;
    let desired = WaveFormat::new(32, 32, &SampleType::Float, MIX_RATE as usize, 2, None);
    let (_def, min) = client.get_device_period().context("no device period")?;
    let mode = StreamMode::PollingShared {
        autoconvert: true,
        buffer_duration_hns: min,
    };
    let delivered = if client
        .initialize_client(&desired, &Direction::Capture, &mode)
        .is_ok()
    {
        (2u16, MIX_RATE, SampleType::Float, 32u16)
    } else {
        let mix = client.get_mixformat().context("no mix format")?;
        let fmt = (
            mix.get_nchannels(),
            mix.get_samplespersec(),
            mix.get_subformat().unwrap_or(SampleType::Float),
            mix.get_bitspersample(),
        );
        client
            .initialize_client(&mix, &Direction::Capture, &mode)
            .context("audio client init failed")?;
        fmt
    };
    let (channels, rate, kind, bits) = delivered;
    let blockalign = (channels as usize * (bits as usize / 8)).max(1);
    let capture: AudioCaptureClient = client
        .get_audiocaptureclient()
        .context("no capture client")?;
    client.start_stream().context("stream start failed")?;
    let deadline = std::time::Instant::now() + Duration::from_millis(millis.max(20));
    let mut bytes: VecDeque<u8> = VecDeque::new();
    while std::time::Instant::now() < deadline {
        let _ = capture.read_from_device_to_deque(&mut bytes);
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = client.stop_stream();
    let whole = bytes.len() / blockalign;
    if whole == 0 {
        return Ok(0.0);
    }
    let contiguous = bytes.make_contiguous();
    let mono = to_mono_48k(
        &contiguous[..whole * blockalign],
        channels,
        rate,
        kind,
        bits,
    );
    Ok(mono.iter().fold(0.0f32, |a, &b| a.max(b.abs())))
}

/// A persistent microphone meter. The WASAPI endpoint lives entirely on its
/// worker thread; callers only perform a lock-free read of the latest value.
pub struct MicMeterHandle {
    level: SharedLevel,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl MicMeterHandle {
    pub fn level(&self) -> f32 {
        load_level(&self.level)
    }

    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
        self.level.store(0.0f32.to_bits(), Ordering::Relaxed);
    }
}

impl Drop for MicMeterHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Opens one long-lived WASAPI capture stream and keeps it alive until the
/// handle is stopped. Device failures are retried so unplugging a microphone
/// does not permanently kill the meter.
pub fn spawn_mic_meter(device_id: Option<String>) -> anyhow::Result<MicMeterHandle> {
    use anyhow::Context;

    let level = shared_level();
    let stop = Arc::new(AtomicBool::new(false));
    let worker_level = level.clone();
    let worker_stop = stop.clone();
    let join = std::thread::Builder::new()
        .name("kelios-mic-meter".into())
        .spawn(move || {
            while !worker_stop.load(Ordering::Relaxed) {
                if let Err(err) = meter_session(
                    device_id.as_deref(),
                    worker_level.clone(),
                    worker_stop.clone(),
                ) {
                    worker_level.store(0.0f32.to_bits(), Ordering::Relaxed);
                    if !worker_stop.load(Ordering::Relaxed) {
                        warn!("microphone meter unavailable, retrying: {err:#}");
                    }
                }
                // Stop-aware retry delay, bounded so shutdown remains quick.
                for _ in 0..10 {
                    if worker_stop.load(Ordering::Relaxed) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        })
        .context("failed to spawn microphone meter thread")?;

    Ok(MicMeterHandle {
        level,
        stop,
        join: Some(join),
    })
}

fn push_capped_scaled(queue: &mut VecDeque<StereoFrame>, samples: &[StereoFrame], gain: f32) {
    queue.extend(samples.iter().map(|frame| {
        [
            (frame[0] * gain).clamp(-1.0, 1.0),
            (frame[1] * gain).clamp(-1.0, 1.0),
        ]
    }));
    if queue.len() > MAX_QUEUED_FRAMES {
        let stale = queue.len().saturating_sub(RECOVERY_QUEUED_FRAMES);
        queue.drain(..stale);
    }
}

/// Opens a persistent WASAPI loopback stream for the selected render
/// endpoint. It shares the same lock-free display level as recording capture,
/// while discarding sample data after metering.
pub fn spawn_system_meter(device_id: Option<String>) -> anyhow::Result<MicMeterHandle> {
    use anyhow::Context;

    let level = shared_level();
    let stop = Arc::new(AtomicBool::new(false));
    let worker_level = level.clone();
    let worker_stop = stop.clone();
    let join = std::thread::Builder::new()
        .name("kelios-system-meter".into())
        .spawn(move || {
            capture_with_retry(
                Direction::Render,
                true,
                device_id,
                Arc::new(Mutex::new(Mixer::new(true, false))),
                worker_stop,
                Arc::new(AtomicBool::new(false)),
                Some(worker_level),
                None,
            );
        })
        .context("failed to spawn system audio meter thread")?;

    Ok(MicMeterHandle {
        level,
        stop,
        join: Some(join),
    })
}

fn meter_session(
    device_id: Option<&str>,
    level: SharedLevel,
    stop: Arc<AtomicBool>,
) -> anyhow::Result<()> {
    use anyhow::Context;

    let _ = wasapi::initialize_mta();
    let enumerator = DeviceEnumerator::new().context("no audio device enumerator")?;
    let device = match device_id.filter(|s| !s.is_empty()) {
        Some(id) => enumerator
            .get_device(id)
            .or_else(|_| enumerator.get_default_device(&Direction::Capture))?,
        None => enumerator.get_default_device(&Direction::Capture)?,
    };
    let mut client = device.get_iaudioclient().context("no audio client")?;
    let desired = WaveFormat::new(32, 32, &SampleType::Float, MIX_RATE as usize, 2, None);
    let (_default_period, min_period) = client.get_device_period().context("no device period")?;
    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: min_period,
    };
    let delivered = if client
        .initialize_client(&desired, &Direction::Capture, &mode)
        .is_ok()
    {
        (2u16, MIX_RATE, SampleType::Float, 32u16)
    } else {
        let mix = client.get_mixformat().context("no mix format")?;
        let format = (
            mix.get_nchannels(),
            mix.get_samplespersec(),
            mix.get_subformat().unwrap_or(SampleType::Float),
            mix.get_bitspersample(),
        );
        client
            .initialize_client(&mix, &Direction::Capture, &mode)
            .context("microphone meter client init failed")?;
        format
    };
    let (channels, rate, kind, bits) = delivered;
    let blockalign = (channels as usize * (bits as usize / 8)).max(1);
    let capture: AudioCaptureClient = client
        .get_audiocaptureclient()
        .context("no microphone capture client")?;
    let event = client
        .set_get_eventhandle()
        .context("no microphone meter event")?;
    client
        .start_stream()
        .context("microphone meter stream start failed")?;
    info!("microphone meter live: {channels}ch @{rate}Hz ({bits}-bit)");

    let mut bytes = VecDeque::with_capacity(1 << 16);
    let mut failures = 0u32;
    while !stop.load(Ordering::Relaxed) {
        if event.wait_for_event(100).is_err() {
            update_level(&level, 0.0);
            continue;
        }
        let mut read_any = false;
        loop {
            match capture.get_next_packet_size() {
                Ok(Some(frames)) if frames > 0 => {
                    if capture.read_from_device_to_deque(&mut bytes).is_err() {
                        failures += 1;
                        break;
                    }
                    failures = 0;
                    read_any = true;
                }
                Ok(_) => break,
                Err(_) => {
                    failures += 1;
                    break;
                }
            }
        }
        if failures > 20 {
            let _ = client.stop_stream();
            anyhow::bail!("microphone stopped responding");
        }
        let whole = bytes.len() / blockalign;
        if read_any && whole > 0 {
            let take = whole * blockalign;
            let chunk: Vec<u8> = bytes.drain(..take).collect();
            let mono = to_mono_48k(&chunk, channels, rate, kind, bits);
            let peak = mono
                .iter()
                .fold(0.0f32, |value, sample| value.max(sample.abs()));
            update_level(&level, peak);
        } else {
            update_level(&level, 0.0);
        }
    }
    let _ = client.stop_stream();
    level.store(0.0f32.to_bits(), Ordering::Relaxed);
    info!("microphone meter stopped");
    Ok(())
}

/// Spawns loopback and/or mic capture threads feeding `mixer`.
///
/// Each source is best-effort: a missing device logs a warning and that
/// source stays silent instead of failing the recording. Returns the
/// thread handles (joined by the engine on stop).
pub fn spawn_audio_capture(
    sources: AudioSources,
    mixer: Arc<Mutex<Mixer>>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    mic_level: SharedLevel,
    system_level: SharedLevel,
) -> Vec<JoinHandle<()>> {
    let mut joins = Vec::new();
    if sources.system {
        let (mixer, stop, paused) = (mixer.clone(), stop.clone(), paused.clone());
        let device = sources.system_device.clone();
        joins.push(
            std::thread::Builder::new()
                .name("kelios-audio-sys".into())
                .spawn(move || {
                    capture_with_retry(
                        Direction::Render,
                        true,
                        device,
                        mixer,
                        stop,
                        paused,
                        Some(system_level),
                        None,
                    );
                })
                .expect("failed to spawn system audio thread"),
        );
    }
    if sources.mic {
        let device = sources.mic_device.clone();
        let voice_processing = sources.voice_processing;
        if voice_processing == VoiceProcessing::Off {
            let (mixer, stop, paused) = (mixer.clone(), stop.clone(), paused.clone());
            joins.push(
                std::thread::Builder::new()
                    .name("kelios-audio-mic".into())
                    .spawn(move || {
                        capture_with_retry(
                            Direction::Capture,
                            false,
                            device,
                            mixer,
                            stop,
                            paused,
                            Some(mic_level),
                            None,
                        );
                    })
                    .expect("failed to spawn mic thread"),
            );
        } else {
            let (voice_tx, voice_rx) = bounded::<Vec<StereoFrame>>(VOICE_QUEUE_CAPACITY);
            let capture_mixer = mixer.clone();
            let processing_mixer = mixer.clone();
            let capture_stop = stop.clone();
            let capture_paused = paused.clone();
            joins.push(
                std::thread::Builder::new()
                    .name("kelios-audio-mic".into())
                    .spawn(move || {
                        capture_with_retry(
                            Direction::Capture,
                            false,
                            device,
                            capture_mixer,
                            capture_stop,
                            capture_paused,
                            None,
                            Some(voice_tx),
                        );
                    })
                    .expect("failed to spawn mic thread"),
            );
            joins.push(
                std::thread::Builder::new()
                    .name("kelios-voice-processing".into())
                    .spawn(move || {
                        run_voice_processing(
                            voice_rx,
                            processing_mixer,
                            stop,
                            paused,
                            mic_level,
                            voice_processing,
                        );
                    })
                    .expect("failed to spawn voice-processing thread"),
            );
        }
    }
    joins
}

/// Keeps a requested source alive across endpoint invalidation, default-device
/// changes, sleep/resume, and USB reconnects.
fn capture_with_retry(
    endpoint: Direction,
    loopback: bool,
    device_id: Option<String>,
    mixer: Arc<Mutex<Mixer>>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    level: Option<SharedLevel>,
    voice_tx: Option<Sender<Vec<StereoFrame>>>,
) {
    while !stop.load(Ordering::Relaxed) {
        if let Err(err) = capture_loop(
            endpoint.clone(),
            loopback,
            device_id.clone(),
            mixer.clone(),
            stop.clone(),
            paused.clone(),
            level.clone(),
            voice_tx.clone(),
        ) {
            if !stop.load(Ordering::Relaxed) {
                warn!(
                    "{} audio unavailable, retrying: {err:#}",
                    if loopback { "system" } else { "microphone" }
                );
            }
        }
        if let Some(level) = &level {
            level.store(0.0f32.to_bits(), Ordering::Relaxed);
        }
        for _ in 0..10 {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// One device capture loop.
///
/// `loopback` selects a capture client on the default *render* endpoint
/// (WASAPI loopback) instead of the default capture endpoint (mic).
/// An explicit `device_id` opens that endpoint; missing/stale IDs fall
/// back to the direction default so unplugging never fails a recording.
fn capture_loop(
    endpoint: Direction,
    loopback: bool,
    device_id: Option<String>,
    mixer: Arc<Mutex<Mixer>>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    level: Option<SharedLevel>,
    voice_tx: Option<Sender<Vec<StereoFrame>>>,
) -> anyhow::Result<()> {
    use anyhow::Context;
    // Every worker owns its COM apartment.
    let _ = wasapi::initialize_mta();
    let enumerator = DeviceEnumerator::new().context("no audio device enumerator")?;
    let device = match device_id.as_deref().filter(|s| !s.is_empty()) {
        Some(id) => match enumerator.get_device(id) {
            Ok(d) => {
                info!("audio: using selected endpoint");
                d
            }
            Err(_) => {
                warn!("selected audio endpoint gone, using default");
                enumerator
                    .get_default_device(&endpoint)
                    .context("no default audio device for capture")?
            }
        },
        None => enumerator
            .get_default_device(&endpoint)
            .context("no default audio device for capture")?,
    };
    let mut client = device.get_iaudioclient().context("no audio client")?;

    // Prefer device-rate-independent f32 stereo 48 kHz and let WASAPI
    // convert; fall back to the raw mix format on stubborn devices.
    let desired = WaveFormat::new(32, 32, &SampleType::Float, MIX_RATE as usize, 2, None);
    let (_def_period, min_period) = client.get_device_period().context("no device period")?;
    // Event-driven shared mode avoids polling COM on the process scheduler.
    // The separate media-clock writer supplies silence for packet underruns.
    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: min_period,
    };
    let delivered = if client
        .initialize_client(&desired, &Direction::Capture, &mode)
        .is_ok()
    {
        (2u16, MIX_RATE, SampleType::Float, 32u16)
    } else {
        let mix = client.get_mixformat().context("no mix format")?;
        let fmt = (
            mix.get_nchannels(),
            mix.get_samplespersec(),
            mix.get_subformat().unwrap_or(SampleType::Float),
            mix.get_bitspersample(),
        );
        client
            .initialize_client(&mix, &Direction::Capture, &mode)
            .context("audio client init failed")?;
        fmt
    };
    let (channels, rate, kind, bits) = delivered;
    let blockalign = (channels as usize * (bits as usize / 8)).max(1);
    let mut converter = PcmConverter::new(channels, rate, kind, bits, loopback);
    info!(
        "audio capture live: {} {}ch @{}Hz ({}-bit {})",
        if loopback { "loopback" } else { "mic" },
        channels,
        rate,
        bits,
        if kind == SampleType::Float {
            "float"
        } else {
            "int"
        }
    );

    let capture: AudioCaptureClient = client
        .get_audiocaptureclient()
        .context("no capture client")?;
    let event = client
        .set_get_eventhandle()
        .context("no audio capture event")?;
    client.start_stream().context("audio stream start failed")?;

    let mut bytes: VecDeque<u8> = VecDeque::with_capacity(1 << 20);
    let mut failures = 0u32;
    let mut frames_total: u64 = 0;
    while !stop.load(Ordering::Relaxed) {
        if event.wait_for_event(100).is_err() {
            continue;
        }
        loop {
            match capture.get_next_packet_size() {
                Ok(Some(frames)) if frames > 0 => {
                    if capture.read_from_device_to_deque(&mut bytes).is_err() {
                        failures += 1;
                        break;
                    }
                    failures = 0;
                }
                Ok(_) => break,
                Err(_) => {
                    failures += 1;
                    break;
                }
            }
        }
        if failures > 20 {
            warn!("audio device stopped responding, ending source");
            break;
        }
        let whole = bytes.len() / blockalign;
        if whole > 0 {
            let take = whole * blockalign;
            let chunk: Vec<u8> = bytes.drain(..take).collect();
            let converted = converter.convert(&chunk);
            if !converted.is_empty() {
                if paused.load(Ordering::Relaxed) {
                    if let Some(level) = &level {
                        level.store(0.0f32.to_bits(), Ordering::Relaxed);
                    }
                    continue;
                }
                if let Some(level) = &level {
                    let peak = converted
                        .iter()
                        .flat_map(|frame| frame.iter())
                        .fold(0.0f32, |value, sample| value.max(sample.abs()));
                    update_level(level, peak);
                }
                frames_total += converted.len() as u64;
                if loopback {
                    mixer.lock().unwrap().push_sys(&converted);
                } else if let Some(voice_tx) = &voice_tx {
                    match voice_tx.try_send(converted) {
                        Ok(()) => {}
                        Err(TrySendError::Full(_)) => {
                            // Never block the WASAPI thread. The media-clock
                            // writer represents overload as silence.
                        }
                        Err(TrySendError::Disconnected(_)) => return Ok(()),
                    }
                } else {
                    mixer.lock().unwrap().push_mic(&converted);
                }
            }
        }
    }
    let _ = client.stop_stream();
    if let Some(level) = &level {
        level.store(0.0f32.to_bits(), Ordering::Relaxed);
    }
    info!(
        "audio {} stopped: {} frames captured",
        if loopback { "loopback" } else { "mic" },
        frames_total
    );
    Ok(())
}

fn run_voice_processing(
    input: Receiver<Vec<StereoFrame>>,
    mixer: Arc<Mutex<Mixer>>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    level: SharedLevel,
    mode: VoiceProcessing,
) {
    let mut processor = VoiceProcessor::new(mode);
    let mut was_paused = false;
    while !stop.load(Ordering::Relaxed) {
        if paused.load(Ordering::Relaxed) {
            while input.try_recv().is_ok() {}
            if !was_paused {
                processor.reset();
                was_paused = true;
            }
            level.store(0.0f32.to_bits(), Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        was_paused = false;
        let chunk = match input.recv_timeout(Duration::from_millis(20)) {
            Ok(chunk) => chunk,
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
        };
        let processed = processor.process(&chunk);
        if processed.is_empty() {
            continue;
        }
        let peak = processed
            .iter()
            .flat_map(|frame| frame.iter())
            .fold(0.0f32, |value, sample| value.max(sample.abs()));
        update_level(&level, peak);
        mixer.lock().unwrap().push_mic(&processed);
    }
    level.store(0.0f32.to_bits(), Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_level_has_fast_attack_and_bounded_decay() {
        let level = shared_level();
        assert_eq!(load_level(&level), 0.0);
        update_level(&level, 0.8);
        assert!((0.7..=0.8).contains(&load_level(&level)));
        update_level(&level, 0.0);
        let decayed = load_level(&level);
        assert!(decayed > 0.0 && decayed < 0.8);
        update_level(&level, f32::NAN);
        assert!(load_level(&level).is_finite());
    }

    #[test]
    fn shared_level_reaches_exact_zero_without_more_audio_packets() {
        assert_eq!(decayed_level(1.0, 1_000), 0.0);
    }

    fn sine_i16_stereo(rate: u32, secs: f32, amp: f32) -> Vec<u8> {
        let n = (rate as f32 * secs) as usize;
        let mut raw = Vec::with_capacity(n * 4);
        for i in 0..n {
            let v = (amp
                * (i as f32 * 440.0 * 2.0 * std::f32::consts::PI / rate as f32).sin()
                * 32767.0) as i16;
            raw.extend_from_slice(&v.to_le_bytes());
            raw.extend_from_slice(&v.to_le_bytes());
        }
        raw
    }

    #[test]
    fn converts_i16_stereo_441_to_mono_48k() {
        let raw = sine_i16_stereo(44100, 0.1, 0.5);
        let out = to_mono_48k(&raw, 2, 44100, SampleType::Int, 16);
        // A streaming resampler retains one boundary frame for interpolation
        // with the next packet.
        assert!((4799..=4800).contains(&out.len()));
        let peak = out.iter().fold(0.0f32, |a, &b| a.max(b.abs()));
        assert!(peak > 0.4 && peak <= 0.5, "peak={peak}");
    }

    #[test]
    fn f32_48k_mono_passthrough() {
        let raw: Vec<u8> = [0.25f32, -0.5, 0.0, 1.0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let out = to_mono_48k(&raw, 1, MIX_RATE, SampleType::Float, 32);
        assert_eq!(out, vec![0.25, -0.5, 0.0, 1.0]);
    }

    #[test]
    fn unsupported_layout_yields_silence_gap() {
        assert!(to_mono_48k(&[0u8; 100], 2, 44100, SampleType::Int, 8).is_empty());
        assert!(to_mono_48k(&[], 2, 44100, SampleType::Int, 16).is_empty());
    }

    #[test]
    fn mixer_passes_system_through_without_mic() {
        let mut m = Mixer::new(true, false);
        assert_eq!(m.pop_mixed(100).unwrap(), vec![[0.0; 2]; 100]);
        m.push_sys(&vec![[0.4; 2]; 200]);
        let out = m.pop_mixed(100).unwrap();
        assert_eq!(out, vec![[0.4; 2]; 100]);
        let out = m.pop_mixed(200).unwrap();
        assert_eq!(&out[..100], &vec![[0.4; 2]; 100]);
        assert_eq!(&out[100..], &vec![[0.0; 2]; 100]);
    }

    #[test]
    fn mixer_averages_mic_and_system() {
        let mut m = Mixer::new(true, true);
        m.push_sys(&vec![[0.6; 2]; 100]);
        m.push_mic(&vec![[0.2; 2]; 100]);
        let out = m.pop_mixed(100).unwrap();
        assert!(out.iter().flatten().all(|&v| (v - 0.8).abs() < 1e-6));
    }

    #[test]
    fn mixer_pads_mic_underrun_with_silence() {
        let mut m = Mixer::new(true, true);
        m.push_sys(&vec![[0.6; 2]; 100]);
        m.push_mic(&vec![[0.2; 2]; 40]);
        let out = m.pop_mixed(100).unwrap();
        assert!((out[0][0] - 0.8).abs() < 1e-6);
        // Mic ran dry: system audio keeps its original loudness.
        assert!((out[80][0] - 0.6).abs() < 1e-6);
    }

    #[test]
    fn mixer_caps_queues_against_stall() {
        let mut m = Mixer::new(true, true);
        m.push_sys(&vec![[0.1; 2]; MAX_QUEUED_FRAMES + 1000]);
        let (sys, _) = m.buffered();
        assert_eq!(sys, RECOVERY_QUEUED_FRAMES);
    }

    #[test]
    fn mixer_uses_mic_as_clock_when_system_audio_is_off() {
        let mut m = Mixer::new(false, true);
        m.push_mic(&[[0.35; 2]; 100]);
        assert_eq!(m.pop_mixed(100).unwrap(), vec![[0.35; 2]; 100]);
    }

    #[test]
    fn mixer_exports_synchronized_unmixed_stems() {
        let mut mixer = Mixer::new(true, true);
        mixer.push_sys(&[[0.6, -0.4]; 3]);
        mixer.push_mic(&[[0.2, 0.1]; 1]);
        let (system, mic) = mixer.pop_stems(3).unwrap();
        assert_eq!(system, vec![[0.6, -0.4]; 3]);
        assert_eq!(mic, vec![[0.2, 0.1], [0.0; 2], [0.0; 2]]);
    }

    #[test]
    fn mixer_applies_input_gain_to_each_stem_and_clamps_samples() {
        let mut mixer = Mixer::new(true, true);
        mixer.set_input_gains(0.5, 2.0);
        mixer.push_sys(&[[0.8, -0.8]]);
        mixer.push_mic(&[[0.75, -0.75]]);

        let (system, mic) = mixer.pop_stems(1).unwrap();
        assert_eq!(system, vec![[0.4, -0.4]]);
        assert_eq!(mic, vec![[1.0, -1.0]]);
    }

    #[test]
    fn system_converter_preserves_stereo() {
        let raw: Vec<u8> = [0.25f32, -0.5, 0.75, -0.25]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        let out = PcmConverter::new(2, MIX_RATE, SampleType::Float, 32, true).convert(&raw);
        assert_eq!(out, vec![[0.25, -0.5], [0.75, -0.25]]);
    }

    #[test]
    fn limiter_prevents_dual_source_clipping() {
        let mut mixer = Mixer::new(true, true);
        mixer.push_sys(&[[1.0; 2]; 960]);
        mixer.push_mic(&[[1.0; 2]; 960]);
        let out = mixer.pop_mixed(960).unwrap();
        let peak = out.iter().flatten().fold(0.0f32, |a, &b| a.max(b.abs()));
        assert!(peak <= 0.981, "peak was {peak}");
    }

    #[test]
    fn disabled_voice_processing_is_sample_exact() {
        let input = vec![[0.25, 0.25], [-0.5, -0.5]];
        assert_eq!(
            VoiceProcessor::new(VoiceProcessing::Off).process(&input),
            input
        );
    }

    #[test]
    fn rnnoise_buffers_complete_ten_millisecond_frames() {
        let mut processor = VoiceProcessor::new(VoiceProcessing::Standard);
        let half = vec![[0.01; 2]; nnnoiseless::DenoiseState::FRAME_SIZE / 2];
        assert!(processor.process(&half).is_empty());
        let output = processor.process(&half);
        assert_eq!(output.len(), nnnoiseless::DenoiseState::FRAME_SIZE);
        assert!(output.iter().flatten().all(|sample| sample.is_finite()));
        assert!(output.iter().flatten().all(|sample| sample.abs() <= 0.98));
    }

    #[test]
    fn studio_chain_produces_bounded_finite_audio() {
        let mut processor = VoiceProcessor::new(VoiceProcessing::Studio);
        let frame = (0..nnnoiseless::DenoiseState::FRAME_SIZE)
            .map(|index| {
                let sample = (index as f32 * 220.0 * 2.0 * std::f32::consts::PI / MIX_RATE as f32)
                    .sin()
                    * 0.8;
                [sample, sample]
            })
            .collect::<Vec<_>>();
        let output = processor.process(&frame);
        assert_eq!(output.len(), frame.len());
        assert!(output.iter().flatten().all(|sample| sample.is_finite()));
        assert!(output.iter().flatten().all(|sample| sample.abs() <= 0.98));
    }
}
