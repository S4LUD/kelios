//! macOS audio boundary and platform-independent mixer.
//!
//! CoreAudio device capture is the next backend milestone. Until then device
//! discovery is empty and recording continues video-only, matching the
//! existing best-effort audio contract.

use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread::JoinHandle,
};

pub const MIX_RATE: u32 = 48_000;
pub type StereoFrame = [f32; 2];
pub type SharedLevel = Arc<AtomicU32>;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VoiceProcessing {
    Off,
    #[default]
    Standard,
    Studio,
}

pub fn shared_level() -> SharedLevel {
    Arc::new(AtomicU32::new(0.0f32.to_bits()))
}
pub fn load_level(level: &SharedLevel) -> f32 {
    f32::from_bits(level.load(Ordering::Relaxed)).clamp(0.0, 1.0)
}

pub struct Mixer {
    sys: VecDeque<StereoFrame>,
    mic: VecDeque<StereoFrame>,
    system_enabled: bool,
    mic_enabled: bool,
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
            limiter_gain: 1.0,
            sys_received: 0,
            mic_received: 0,
        }
    }
    pub fn push_sys(&mut self, samples: &[StereoFrame]) {
        self.sys_received += samples.len() as u64;
        self.sys.extend(samples.iter().copied());
    }
    pub fn push_mic(&mut self, samples: &[StereoFrame]) {
        if self.mic_enabled {
            self.mic_received += samples.len() as u64;
            self.mic.extend(samples.iter().copied());
        }
    }
    pub fn pop_mixed(&mut self, frames: usize) -> Option<Vec<StereoFrame>> {
        if !self.system_enabled && !self.mic_enabled {
            return None;
        }
        let mut out = Vec::with_capacity(frames);
        for _ in 0..frames {
            let sys = if self.system_enabled {
                self.sys.pop_front().unwrap_or([0.0; 2])
            } else {
                [0.0; 2]
            };
            let mic = if self.mic_enabled {
                self.mic.pop_front().unwrap_or([0.0; 2])
            } else {
                [0.0; 2]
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
                    if self.system_enabled {
                        self.sys.pop_front().unwrap_or([0.0; 2])
                    } else {
                        [0.0; 2]
                    }
                })
                .collect(),
            (0..frames)
                .map(|_| {
                    if self.mic_enabled {
                        self.mic.pop_front().unwrap_or([0.0; 2])
                    } else {
                        [0.0; 2]
                    }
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
}

#[derive(Debug, Clone, Default)]
pub struct AudioSources {
    pub system: bool,
    pub mic: bool,
    pub system_device: Option<String>,
    pub mic_device: Option<String>,
    pub voice_processing: VoiceProcessing,
}

#[derive(Debug, Clone)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
}
pub fn list_devices() -> (Vec<AudioDevice>, Vec<AudioDevice>) {
    (Vec::new(), Vec::new())
}
pub fn sample_input_level(_device_id: Option<&str>, _millis: u64) -> f32 {
    0.0
}

pub struct MicMeterHandle {
    level: SharedLevel,
}
impl MicMeterHandle {
    pub fn level(&self) -> f32 {
        load_level(&self.level)
    }
    pub fn stop(self) {}
}
pub fn spawn_mic_meter(_device_id: Option<String>) -> anyhow::Result<MicMeterHandle> {
    Ok(MicMeterHandle {
        level: shared_level(),
    })
}

pub fn spawn_audio_capture(
    _sources: AudioSources,
    _mixer: Arc<Mutex<Mixer>>,
    _stop: Arc<AtomicBool>,
    _paused: Arc<AtomicBool>,
    _mic_level: SharedLevel,
) -> Vec<JoinHandle<()>> {
    Vec::new()
}
