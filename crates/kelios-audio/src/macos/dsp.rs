use super::*;

pub const MIX_RATE: u32 = 48_000;
pub type StereoFrame = [f32; 2];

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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VoiceProcessing {
    Off,
    #[default]
    Standard,
    Studio,
}

pub(super) struct VoiceProcessor {
    mode: VoiceProcessing,
    denoiser: Option<Box<nnnoiseless::DenoiseState<'static>>>,
    input: VecDeque<f32>,
    primed: bool,
    gain: f32,
    high_pass_input: f32,
    high_pass_output: f32,
}

impl VoiceProcessor {
    pub(super) fn new(mode: VoiceProcessing) -> Self {
        Self {
            mode,
            denoiser: (mode != VoiceProcessing::Off).then(nnnoiseless::DenoiseState::new),
            input: VecDeque::new(),
            primed: false,
            gain: 1.0,
            high_pass_input: 0.0,
            high_pass_output: 0.0,
        }
    }

    pub(super) fn process(&mut self, frames: &[StereoFrame]) -> Vec<StereoFrame> {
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
                .expect("enabled denoiser")
                .process_frame(&mut clean, &input);
            for sample in &mut clean {
                *sample = (*sample / 32_768.0).clamp(-1.0, 1.0);
            }
            if !self.primed {
                clean.fill(0.0);
                self.primed = true;
            }
            let rms = (clean.iter().map(|sample| sample * sample).sum::<f32>()
                / clean.len().max(1) as f32)
                .sqrt();
            if vad >= 0.45 && rms > 0.003 {
                let desired = (0.10 / rms).clamp(0.5, 4.0);
                self.gain += (desired - self.gain) * if desired < self.gain { 0.35 } else { 0.035 };
            } else {
                self.gain += (1.0 - self.gain) * 0.005;
            }
            for mut sample in clean {
                sample = (sample * self.gain).clamp(-0.98, 0.98);
                if self.mode == VoiceProcessing::Studio {
                    const HIGH_PASS_ALPHA: f32 = 0.9896;
                    let high_pass =
                        HIGH_PASS_ALPHA * (self.high_pass_output + sample - self.high_pass_input);
                    self.high_pass_input = sample;
                    self.high_pass_output = high_pass;
                    sample = high_pass.clamp(-0.98, 0.98);
                }
                output.push([sample; 2]);
            }
        }
        output
    }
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

pub(super) const MAX_QUEUED_FRAMES: usize = MIX_RATE as usize / 4;
pub(super) const RECOVERY_QUEUED_FRAMES: usize = MIX_RATE as usize / 10;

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
    pub fn pop_mixed(&mut self, frames: usize) -> Option<Vec<StereoFrame>> {
        if !self.system_enabled && !self.mic_enabled {
            return None;
        }
        let mut out = Vec::with_capacity(frames);
        for _ in 0..frames {
            let captured_sys = if self.system_enabled {
                self.sys.pop_front().unwrap_or([0.0; 2])
            } else {
                [0.0; 2]
            };
            let sys = if self.system_muted {
                [0.0; 2]
            } else {
                captured_sys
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
            out.push([sys[0] + mic[0], sys[1] + mic[1]]);
        }
        let peak = out
            .iter()
            .flat_map(|frame| frame.iter())
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        self.limiter_gain = self
            .limiter_gain
            .min(if peak > 0.98 { 0.98 / peak } else { 1.0 });
        for frame in &mut out {
            frame[0] = (frame[0] * self.limiter_gain).clamp(-1.0, 1.0);
            frame[1] = (frame[1] * self.limiter_gain).clamp(-1.0, 1.0);
        }
        self.limiter_gain = (self.limiter_gain + 0.02).min(1.0);
        Some(out)
    }
    pub fn pop_stems(&mut self, frames: usize) -> Option<(Vec<StereoFrame>, Vec<StereoFrame>)> {
        if !self.system_enabled && !self.mic_enabled {
            return None;
        }
        Some((
            (0..frames)
                .map(|_| {
                    let captured = if self.system_enabled {
                        self.sys.pop_front().unwrap_or([0.0; 2])
                    } else {
                        [0.0; 2]
                    };
                    if self.system_muted {
                        [0.0; 2]
                    } else {
                        captured
                    }
                })
                .collect(),
            (0..frames)
                .map(|_| {
                    let captured = if self.mic_enabled {
                        self.mic.pop_front().unwrap_or([0.0; 2])
                    } else {
                        [0.0; 2]
                    };
                    if self.mic_muted { [0.0; 2] } else { captured }
                })
                .collect(),
        ))
    }
    pub fn buffered(&self) -> (usize, usize) {
        (self.sys.len(), self.mic.len())
    }
    pub fn received(&self) -> (u64, u64) {
        (self.sys_received, self.mic_received)
    }
    pub fn clear_queued(&mut self) {
        self.sys.clear();
        self.mic.clear();
    }
    pub fn clear_mic_queued(&mut self) {
        self.mic.clear();
    }
}
