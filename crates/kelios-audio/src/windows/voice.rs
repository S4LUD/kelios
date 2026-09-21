use super::*;

pub const MIX_RATE: u32 = 48_000;
/// One stereo frame on the shared 48 kHz media clock.
pub type StereoFrame = [f32; 2];
pub(super) const VOICE_QUEUE_CAPACITY: usize = 8;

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

pub(super) struct VoiceProcessor {
    mode: VoiceProcessing,
    denoiser: Option<Box<nnnoiseless::DenoiseState<'static>>>,
    input: VecDeque<f32>,
    input_frame: Vec<f32>,
    clean_frame: Vec<f32>,
    primed: bool,
    level_gain: f32,
    high_pass_input: f32,
    high_pass_output: f32,
    presence_low: f32,
    compressor_envelope: f32,
    compressor_gain: f32,
}

impl VoiceProcessor {
    pub(super) fn new(mode: VoiceProcessing) -> Self {
        Self {
            mode,
            denoiser: (mode != VoiceProcessing::Off).then(nnnoiseless::DenoiseState::new),
            input: VecDeque::with_capacity(nnnoiseless::DenoiseState::FRAME_SIZE * 2),
            input_frame: Vec::with_capacity(nnnoiseless::DenoiseState::FRAME_SIZE),
            clean_frame: vec![0.0; nnnoiseless::DenoiseState::FRAME_SIZE],
            primed: false,
            level_gain: 1.0,
            high_pass_input: 0.0,
            high_pass_output: 0.0,
            presence_low: 0.0,
            compressor_envelope: 0.0,
            compressor_gain: 1.0,
        }
    }

    pub(super) fn reset(&mut self) {
        *self = Self::new(self.mode);
    }

    pub(super) fn process(&mut self, frames: &[StereoFrame]) -> Vec<StereoFrame> {
        if self.mode == VoiceProcessing::Off {
            return frames.to_vec();
        }
        self.input.extend(frames.iter().map(|frame| frame[0]));
        let frame_size = nnnoiseless::DenoiseState::FRAME_SIZE;
        let mut output = Vec::with_capacity(frames.len());
        while self.input.len() >= frame_size {
            self.process_frame_into(frame_size, &mut output);
        }
        output
    }

    /// Flushes a final partial RNNoise frame without extending media time.
    pub(super) fn finish(&mut self) -> Vec<StereoFrame> {
        if self.mode == VoiceProcessing::Off || self.input.is_empty() {
            return Vec::new();
        }
        let pending = self.input.len();
        self.input
            .resize(nnnoiseless::DenoiseState::FRAME_SIZE, 0.0);
        let mut output = Vec::with_capacity(pending);
        self.process_frame_into(pending, &mut output);
        output
    }

    fn process_frame_into(&mut self, emitted: usize, output: &mut Vec<StereoFrame>) {
        let frame_size = nnnoiseless::DenoiseState::FRAME_SIZE;
        self.input_frame.clear();
        self.input_frame.extend(
            self.input
                .drain(..frame_size)
                .map(|sample| sample * 32_768.0),
        );
        self.clean_frame.fill(0.0);
        let vad = self
            .denoiser
            .as_mut()
            .expect("enabled voice processing has a denoiser")
            .process_frame(&mut self.clean_frame, &self.input_frame);
        let mut clean = std::mem::take(&mut self.clean_frame);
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
        output.extend(clean.iter().take(emitted).map(|sample| [*sample, *sample]));
        self.clean_frame = clean;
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
