use super::deep_filter::{DeepFilter, FRAME_SIZE};
use super::*;

pub const MIX_RATE: u32 = 48_000;
/// One stereo frame on the shared 48 kHz media clock.
pub type StereoFrame = [f32; 2];

/// One user-facing voice chain rather than independent filters that can
/// conflict. Standard uses the selected offline suppressor alone; Studio adds leveling,
/// speech-focused EQ and compression. Neither runs during capture.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VoiceProcessing {
    Off,
    #[default]
    Standard,
    Studio,
}

pub(super) struct VoiceProcessor {
    mode: VoiceProcessing,
    deep_filter: Option<DeepFilter>,
    rnnoise: Option<Box<nnnoiseless::DenoiseState<'static>>>,
    skip_delay: usize,
    input_frames: usize,
    output_frames: usize,
    finished: bool,
    input: VecDeque<f32>,
    input_frame: Vec<f32>,
    clean_frame: Vec<f32>,
    level_gain: f32,
    high_pass_input: f32,
    high_pass_output: f32,
    presence_low: f32,
    compressor_envelope: f32,
    compressor_gain: f32,
}

impl VoiceProcessor {
    #[cfg(test)]
    pub(super) fn new(mode: VoiceProcessing) -> anyhow::Result<Self> {
        Self::with_backend(mode, NoiseSuppression::DeepFilterNet3)
    }

    pub(super) fn with_backend(mode: VoiceProcessing, backend: NoiseSuppression) -> anyhow::Result<Self> {
        let enabled = mode != VoiceProcessing::Off;
        let rnnoise = (enabled && backend == NoiseSuppression::Rnnoise).then(nnnoiseless::DenoiseState::new);
        let deep_filter = if !enabled || backend != NoiseSuppression::DeepFilterNet3 {
            None
        } else {
            Some(DeepFilter::new()?)
        };
        let skip_delay = if rnnoise.is_some() { FRAME_SIZE } else { deep_filter.as_ref().map_or(0, DeepFilter::delay_frames) };
        Ok(Self {
            mode,
            deep_filter,
            rnnoise,
            skip_delay,
            input_frames: 0,
            output_frames: 0,
            finished: false,
            input: VecDeque::with_capacity(nnnoiseless::DenoiseState::FRAME_SIZE * 2),
            input_frame: Vec::with_capacity(nnnoiseless::DenoiseState::FRAME_SIZE),
            clean_frame: vec![0.0; nnnoiseless::DenoiseState::FRAME_SIZE],
            level_gain: 1.0,
            high_pass_input: 0.0,
            high_pass_output: 0.0,
            presence_low: 0.0,
            compressor_envelope: 0.0,
            compressor_gain: 1.0,
        })
    }

    #[cfg(test)]
    pub(super) fn reset(&mut self) -> anyhow::Result<()> {
        if let Some(model) = self.deep_filter.as_mut() {
            model.reset()?;
        }
        if self.rnnoise.is_some() { self.rnnoise = Some(nnnoiseless::DenoiseState::new()); }
        self.input.clear();
        self.input_frames = 0;
        self.output_frames = 0;
        self.finished = false;
        self.skip_delay = if self.rnnoise.is_some() { FRAME_SIZE } else { self.deep_filter.as_ref().map_or(0, DeepFilter::delay_frames) };
        self.level_gain = 1.0;
        self.high_pass_input = 0.0;
        self.high_pass_output = 0.0;
        self.presence_low = 0.0;
        self.compressor_envelope = 0.0;
        self.compressor_gain = 1.0;
        Ok(())
    }


    pub(super) fn process(&mut self, frames: &[StereoFrame]) -> anyhow::Result<Vec<StereoFrame>> {
        anyhow::ensure!(!self.finished, "voice stream must be reset after finishing");
        self.input_frames += frames.len();
        if self.mode == VoiceProcessing::Off {
            self.output_frames += frames.len();
            return Ok(frames.to_vec());
        }
        self.input.extend(frames.iter().map(|frame| {
            if frame[0].is_finite() {
                frame[0].clamp(-1.0, 1.0)
            } else {
                0.0
            }
        }));
        let frame_size = FRAME_SIZE;
        let mut output = Vec::with_capacity(frames.len());
        while self.input.len() >= frame_size {
            self.process_frame_into(&mut output)?;
        }
        Ok(output)
    }

    /// Drain model lookahead as well as a partial frame. Never lose the final
    /// syllables or add samples to the source timeline.
    pub(super) fn finish(&mut self) -> anyhow::Result<Vec<StereoFrame>> {
        if self.finished {
            return Ok(Vec::new());
        }
        if self.mode == VoiceProcessing::Off || self.input_frames == 0 {
            self.finished = true;
            return Ok(Vec::new());
        }
        let remaining = self.input_frames - self.output_frames;
        let mut output = Vec::with_capacity(remaining);
        let budget = (remaining + self.skip_delay).div_ceil(FRAME_SIZE) + 1;
        for _ in 0..budget {
            if self.output_frames == self.input_frames {
                break;
            }
            self.input.resize(FRAME_SIZE, 0.0);
            self.process_frame_into(&mut output)?;
        }
        anyhow::ensure!(
            self.output_frames == self.input_frames,
            "voice model did not drain its lookahead"
        );
        self.finished = true;
        self.input.clear();
        Ok(output)
    }

    fn process_frame_into(&mut self, output: &mut Vec<StereoFrame>) -> anyhow::Result<()> {
        let frame_size = FRAME_SIZE;
        self.input_frame.clear();
        self.input_frame.extend(self.input.drain(..frame_size));
        self.clean_frame.fill(0.0);
        let confidence = if let Some(rnnoise) = self.rnnoise.as_mut() {
            for sample in &mut self.input_frame { *sample *= 32_768.0; }
            let confidence = rnnoise.process_frame(&mut self.clean_frame, &self.input_frame);
            for sample in &mut self.clean_frame { *sample /= 32_768.0; }
            confidence
        } else {
            let snr = self
                .deep_filter
                .as_mut()
                .expect("enabled processing has an offline model")
                .process(&self.input_frame, &mut self.clean_frame)?;
            // This is an SNR estimate, not a speaker/animal classifier.
            if snr >= 10.0 { 1.0 } else { 0.0 }
        };
        let mut clean = std::mem::take(&mut self.clean_frame);
        for sample in &mut clean {
            *sample = sample.clamp(-1.0, 1.0);
        }
        if self.mode == VoiceProcessing::Studio {
            self.apply_leveling(&mut clean, confidence);
            self.apply_studio_enhancement(&mut clean);
        }
        let skip = self.skip_delay.min(frame_size);
        self.skip_delay -= skip;
        let emitted = (frame_size - skip).min(self.input_frames - self.output_frames);
        output.extend(
            clean
                .iter()
                .skip(skip)
                .take(emitted)
                .map(|sample| [*sample, *sample]),
        );
        self.output_frames += emitted;
        self.clean_frame = clean;
        Ok(())
    }

    fn apply_leveling(&mut self, samples: &mut [f32], vad: f32) {
        let rms = (samples.iter().map(|sample| sample * sample).sum::<f32>()
            / samples.len().max(1) as f32)
            .sqrt();
        // Adapt only while speech is likely present. This prevents silence
        // and residual room noise from being amplified between sentences.
        if vad >= 0.45 && rms > 0.003 {
            let desired = (0.10 / rms).clamp(0.5, 2.0);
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
