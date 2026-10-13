use super::*;

/// If a source exceeds 250 ms of queued audio, catch it up to 100 ms. This
/// absorbs normal scheduling jitter without allowing device-clock drift to
/// become noticeable A/V latency.
pub(super) const MAX_QUEUED_FRAMES: usize = MIX_RATE as usize / 4;
pub(super) const RECOVERY_QUEUED_FRAMES: usize = MIX_RATE as usize / 10;
/// Lock-free audio level shared between native capture and the UI. Keeping the
/// last update time prevents a meter from freezing when a quiet device stops
/// delivering packets altogether.
pub struct AudioLevel {
    value: AtomicU32,
    updated_ms: AtomicU64,
}

impl AudioLevel {
    pub(super) fn store(&self, bits: u32, ordering: Ordering) {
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

pub(super) fn decayed_level(value: f32, elapsed_ms: u64) -> f32 {
    let displayed = value * LEVEL_RELEASE_PER_10_MS.powf(elapsed_ms as f32 / 10.0);
    if displayed <= LEVEL_SILENCE_FLOOR {
        0.0
    } else {
        displayed
    }
}

pub(super) fn update_level(level: &SharedLevel, peak: f32) {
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
pub(super) struct PcmConverter {
    channels: usize,
    rate: u32,
    kind: SampleType,
    bits: u16,
    preserve_stereo: bool,
    previous: Option<StereoFrame>,
    phase: f64,
}

impl PcmConverter {
    pub(super) fn new(
        channels: u16,
        rate: u32,
        kind: SampleType,
        bits: u16,
        preserve_stereo: bool,
    ) -> Self {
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

    pub(super) fn convert(&mut self, raw: &[u8]) -> Vec<StereoFrame> {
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
    system_muted: bool,
    mic_enabled: bool,
    mic_muted: bool,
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
            system_muted: false,
            mic_enabled,
            mic_muted: false,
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
    pub fn set_mic_muted(&mut self, muted: bool) {
        self.mic_muted = self.mic_enabled && muted;
    }

    pub fn set_mic_enabled(&mut self, enabled: bool) {
        self.mic_enabled = enabled;
        self.mic_muted = false;
        if !enabled {
            self.mic.clear();
        }
    }

    pub fn mic_muted(&self) -> bool {
        self.mic_muted
    }

    pub fn set_system_muted(&mut self, muted: bool) {
        self.system_muted = self.system_enabled && muted;
    }

    pub fn system_muted(&self) -> bool {
        self.system_muted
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
            let captured_system = if self.system_enabled {
                self.sys.pop_front().unwrap_or([0.0; 2])
            } else {
                [0.0; 2]
            };
            let system = if self.system_muted {
                [0.0; 2]
            } else {
                captured_system
            };
            let captured_mic = if self.mic_enabled {
                self.mic.pop_front().unwrap_or([0.0; 2])
            } else {
                [0.0; 2]
            };
            let mic = if self.mic_muted {
                [0.0; 2]
            } else {
                captured_mic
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
    /// Snapshot raw stems and drain the mix exactly once.
    pub fn pop_mixed_with_stems(&mut self, frames: usize) -> Option<(Vec<StereoFrame>, Vec<StereoFrame>, Vec<StereoFrame>)> {
        let system = (0..frames).map(|i| if self.system_enabled && !self.system_muted { self.sys.get(i).copied().unwrap_or([0.0; 2]) } else { [0.0; 2] }).collect();
        let mic = (0..frames).map(|i| if self.mic_enabled && !self.mic_muted { self.mic.get(i).copied().unwrap_or([0.0; 2]) } else { [0.0; 2] }).collect();
        self.pop_mixed(frames).map(|mixed| (mixed, system, mic))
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
            let captured_system = if self.system_enabled {
                self.sys.pop_front().unwrap_or([0.0; 2])
            } else {
                [0.0; 2]
            };
            system.push(if self.system_muted {
                [0.0; 2]
            } else {
                captured_system
            });
            let captured_mic = if self.mic_enabled {
                self.mic.pop_front().unwrap_or([0.0; 2])
            } else {
                [0.0; 2]
            };
            mic.push(if self.mic_muted {
                [0.0; 2]
            } else {
                captured_mic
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

    pub fn clear_mic_queued(&mut self) {
        self.mic.clear();
    }
}

// ---------------------------------------------------------------------------
// Device capture (Windows/WASAPI).
// ---------------------------------------------------------------------------
