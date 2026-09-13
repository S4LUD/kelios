//! macOS microphone capture through CoreAudio and system-audio capture through
//! ScreenCaptureKit. Both sources are normalized to the engine's 48 kHz stereo
//! media clock before entering the shared mixer.

use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use cpal::{
    SampleFormat, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use screencapturekit::prelude::*;
use tracing::{info, warn};

pub const MIX_RATE: u32 = 48_000;
pub type StereoFrame = [f32; 2];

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
    gain: f32,
    high_pass_input: f32,
    high_pass_output: f32,
}

impl VoiceProcessor {
    fn new(mode: VoiceProcessing) -> Self {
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

const MAX_QUEUED_FRAMES: usize = MIX_RATE as usize / 4;
const RECOVERY_QUEUED_FRAMES: usize = MIX_RATE as usize / 10;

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
    let inputs = cpal::default_host()
        .input_devices()
        .map(|devices| {
            devices
                .filter_map(|device| {
                    Some(AudioDevice {
                        id: device.id().ok()?.to_string(),
                        name: device.description().ok()?.name().to_owned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    (
        vec![AudioDevice {
            id: "macos-system-audio".into(),
            name: "Mac system audio".into(),
        }],
        inputs,
    )
}

pub fn sample_input_level(device_id: Option<&str>, millis: u64) -> f32 {
    let level = shared_level();
    let stop = Arc::new(AtomicBool::new(false));
    let join = spawn_mic_thread(
        device_id.map(str::to_owned),
        Arc::new(Mutex::new(Mixer::new(false, true))),
        stop.clone(),
        Arc::new(AtomicBool::new(false)),
        level.clone(),
        VoiceProcessing::Off,
    );
    thread::sleep(Duration::from_millis(millis));
    stop.store(true, Ordering::Relaxed);
    if let Some(join) = join {
        let _ = join.join();
    }
    load_level(&level)
}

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
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}
pub fn spawn_mic_meter(device_id: Option<String>) -> anyhow::Result<MicMeterHandle> {
    let level = shared_level();
    let stop = Arc::new(AtomicBool::new(false));
    let join = spawn_mic_thread(
        device_id,
        Arc::new(Mutex::new(Mixer::new(false, true))),
        stop.clone(),
        Arc::new(AtomicBool::new(false)),
        level.clone(),
        VoiceProcessing::Off,
    )
    .context("failed to start microphone meter")?;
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

pub fn spawn_system_meter(_device_id: Option<String>) -> anyhow::Result<MicMeterHandle> {
    let level = shared_level();
    let stop = Arc::new(AtomicBool::new(false));
    let worker_level = level.clone();
    let worker_stop = stop.clone();
    let join = thread::Builder::new()
        .name("kelios-system-meter-macos".into())
        .spawn(move || {
            if let Err(error) = run_system_audio(
                Arc::new(Mutex::new(Mixer::new(true, false))),
                worker_stop,
                Arc::new(AtomicBool::new(false)),
                Some(worker_level),
            ) {
                warn!("system audio meter unavailable: {error:#}");
            }
        })
        .context("failed to start system audio meter")?;
    Ok(MicMeterHandle {
        level,
        stop,
        join: Some(join),
    })
}

pub fn spawn_audio_capture(
    sources: AudioSources,
    mixer: Arc<Mutex<Mixer>>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    mic_level: SharedLevel,
    system_level: SharedLevel,
) -> Vec<JoinHandle<()>> {
    let mut joins = Vec::new();
    if sources.mic
        && let Some(join) = spawn_mic_thread(
            sources.mic_device,
            mixer.clone(),
            stop.clone(),
            paused.clone(),
            mic_level,
            sources.voice_processing,
        )
    {
        joins.push(join);
    }
    if sources.system
        && let Ok(join) = thread::Builder::new()
            .name("kelios-system-audio-macos".into())
            .spawn(move || {
                if let Err(error) = run_system_audio(mixer, stop, paused, Some(system_level)) {
                    warn!("system audio unavailable: {error:#}");
                }
            })
    {
        joins.push(join);
    }
    joins
}

fn selected_input(device_id: Option<&str>) -> Result<cpal::Device> {
    let host = cpal::default_host();
    if let Some(id) = device_id.filter(|id| !id.is_empty())
        && let Ok(parsed) = id.parse()
        && let Some(device) = host.device_by_id(&parsed)
    {
        return Ok(device);
    }
    host.default_input_device()
        .context("no microphone is available")
}

struct Resampler {
    source_rate: u32,
    channels: usize,
    phase: f64,
}

impl Resampler {
    fn new(source_rate: u32, channels: u16) -> Self {
        Self {
            source_rate: source_rate.max(1),
            channels: channels.max(1) as usize,
            phase: 0.0,
        }
    }

    fn convert(&mut self, input: &[f32]) -> Vec<StereoFrame> {
        let source = input
            .chunks_exact(self.channels)
            .map(|frame| {
                let mono = frame.iter().copied().sum::<f32>() / self.channels as f32;
                [mono.clamp(-1.0, 1.0); 2]
            })
            .collect::<Vec<_>>();
        if self.source_rate == MIX_RATE {
            return source;
        }
        let step = self.source_rate as f64 / MIX_RATE as f64;
        let mut output = Vec::with_capacity(
            (source.len() as f64 * MIX_RATE as f64 / self.source_rate as f64).ceil() as usize,
        );
        while self.phase < source.len() as f64 {
            output.push(source[self.phase as usize]);
            self.phase += step;
        }
        self.phase -= source.len() as f64;
        output
    }
}

fn spawn_mic_thread(
    device_id: Option<String>,
    mixer: Arc<Mutex<Mixer>>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    level: SharedLevel,
    voice_processing: VoiceProcessing,
) -> Option<JoinHandle<()>> {
    thread::Builder::new()
        .name("kelios-microphone-macos".into())
        .spawn(move || {
            if let Err(error) = run_microphone(
                device_id.as_deref(),
                mixer,
                &stop,
                paused,
                level.clone(),
                voice_processing,
            ) && !stop.load(Ordering::Relaxed)
            {
                warn!("microphone unavailable: {error:#}");
            }
            level.store(0.0f32.to_bits(), Ordering::Relaxed);
        })
        .ok()
}

fn deliver_microphone(
    samples: &[f32],
    resampler: &Arc<Mutex<Resampler>>,
    mixer: &Arc<Mutex<Mixer>>,
    paused: &AtomicBool,
    level: &SharedLevel,
    processor: &Arc<Mutex<VoiceProcessor>>,
) {
    if paused.load(Ordering::Relaxed) {
        return;
    }
    let frames = resampler
        .lock()
        .unwrap_or_else(|value| value.into_inner())
        .convert(samples);
    let peak = frames
        .iter()
        .map(|frame| frame[0].abs())
        .fold(0.0f32, f32::max);
    update_level(level, peak);
    let frames = processor
        .lock()
        .unwrap_or_else(|value| value.into_inner())
        .process(&frames);
    mixer
        .lock()
        .unwrap_or_else(|value| value.into_inner())
        .push_mic(&frames);
}

fn run_microphone(
    device_id: Option<&str>,
    mixer: Arc<Mutex<Mixer>>,
    stop: &AtomicBool,
    paused: Arc<AtomicBool>,
    level: SharedLevel,
    voice_processing: VoiceProcessing,
) -> Result<()> {
    let device = selected_input(device_id)?;
    let supported = device
        .default_input_config()
        .context("microphone has no input format")?;
    let sample_format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let resampler = Arc::new(Mutex::new(Resampler::new(
        config.sample_rate,
        config.channels,
    )));
    let processor = Arc::new(Mutex::new(VoiceProcessor::new(voice_processing)));
    let error_callback = |error| warn!("CoreAudio stream error: {error}");
    let stream = match sample_format {
        SampleFormat::F32 => {
            let (r, m, p, l, v) = (
                resampler.clone(),
                mixer.clone(),
                paused.clone(),
                level.clone(),
                processor.clone(),
            );
            device.build_input_stream(
                config,
                move |data: &[f32], _| deliver_microphone(data, &r, &m, &p, &l, &v),
                error_callback,
                None,
            )?
        }
        SampleFormat::I16 => {
            let (r, m, p, l, v) = (
                resampler.clone(),
                mixer.clone(),
                paused.clone(),
                level.clone(),
                processor.clone(),
            );
            device.build_input_stream(
                config,
                move |data: &[i16], _| {
                    let samples = data
                        .iter()
                        .map(|sample| *sample as f32 / 32768.0)
                        .collect::<Vec<_>>();
                    deliver_microphone(&samples, &r, &m, &p, &l, &v);
                },
                error_callback,
                None,
            )?
        }
        SampleFormat::U16 => {
            let (r, m, p, l, v) = (
                resampler.clone(),
                mixer.clone(),
                paused.clone(),
                level.clone(),
                processor.clone(),
            );
            device.build_input_stream(
                config,
                move |data: &[u16], _| {
                    let samples = data
                        .iter()
                        .map(|sample| (*sample as f32 - 32768.0) / 32768.0)
                        .collect::<Vec<_>>();
                    deliver_microphone(&samples, &r, &m, &p, &l, &v);
                },
                error_callback,
                None,
            )?
        }
        format => bail!("unsupported microphone sample format: {format}"),
    };
    stream.play().context("could not start microphone")?;
    info!("microphone live: {device}");
    while !stop.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(25));
    }
    drop(stream);
    Ok(())
}

struct SystemAudioHandler {
    mixer: Arc<Mutex<Mixer>>,
    paused: Arc<AtomicBool>,
    level: Option<SharedLevel>,
}

impl SCStreamOutputTrait for SystemAudioHandler {
    fn did_output_sample_buffer(&self, sample: CMSampleBuffer, output_type: SCStreamOutputType) {
        if output_type != SCStreamOutputType::Audio {
            return;
        }
        if self.paused.load(Ordering::Relaxed) {
            if let Some(level) = &self.level {
                level.store(0.0f32.to_bits(), Ordering::Relaxed);
            }
            return;
        }
        let Some(buffers) = sample.audio_buffer_list() else {
            return;
        };
        let mut frames = Vec::new();
        if buffers.num_buffers() == 1 {
            if let Some(buffer) = buffers.get(0) {
                let channels = buffer.number_channels().max(1) as usize;
                let samples = buffer
                    .data()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|bytes| f32::from_ne_bytes(*bytes))
                    .collect::<Vec<_>>();
                for values in samples.chunks_exact(channels) {
                    frames.push(if channels == 1 {
                        [values[0]; 2]
                    } else {
                        [values[0], values[1]]
                    });
                }
            }
        } else if let (Some(left), Some(right)) = (buffers.get(0), buffers.get(1)) {
            let left = left.data().as_chunks::<4>().0.iter();
            let right = right.data().as_chunks::<4>().0.iter();
            frames.extend(
                left.zip(right)
                    .map(|(left, right)| [f32::from_ne_bytes(*left), f32::from_ne_bytes(*right)]),
            );
        }
        if !frames.is_empty() {
            if let Some(level) = &self.level {
                let peak = frames
                    .iter()
                    .flat_map(|frame| frame.iter())
                    .fold(0.0f32, |value, sample| value.max(sample.abs()));
                update_level(level, peak);
            }
            self.mixer
                .lock()
                .unwrap_or_else(|value| value.into_inner())
                .push_sys(&frames);
        }
    }
}

fn run_system_audio(
    mixer: Arc<Mutex<Mixer>>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    level: Option<SharedLevel>,
) -> Result<()> {
    let content = SCShareableContent::get().context("ScreenCaptureKit content is unavailable")?;
    let display = content
        .displays()
        .into_iter()
        .next()
        .context("no display is available")?;
    let filter = SCContentFilter::create()
        .with_display(&display)
        .with_excluding_windows(&[])
        .build();
    let config = SCStreamConfiguration::new()
        .with_width(2)
        .with_height(2)
        .with_captures_audio(true)
        .with_excludes_current_process_audio(true)
        .with_sample_rate(MIX_RATE as i32)
        .with_channel_count(2);
    let mut stream = SCStream::new(&filter, &config);
    stream.add_output_handler(
        SystemAudioHandler {
            mixer,
            paused,
            level: level.clone(),
        },
        SCStreamOutputType::Audio,
    );
    stream
        .start_capture()
        .context("could not start system-audio capture")?;
    info!("macOS system audio live");
    while !stop.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(25));
    }
    stream
        .stop_capture()
        .context("could not stop system-audio capture")?;
    if let Some(level) = level {
        level.store(0.0f32.to_bits(), Ordering::Relaxed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_level_reaches_exact_zero_without_more_audio_packets() {
        assert_eq!(decayed_level(1.0, 1_000), 0.0);
    }

    #[test]
    fn resampler_preserves_media_duration() {
        let mut resampler = Resampler::new(44_100, 1);
        let output = resampler.convert(&vec![0.25; 44_100]);
        assert!((output.len() as isize - MIX_RATE as isize).abs() <= 1);
        assert!(output.iter().all(|frame| *frame == [0.25, 0.25]));
    }

    #[test]
    fn mixer_caps_device_clock_backlog() {
        let mut mixer = Mixer::new(true, false);
        mixer.push_sys(&vec![[0.1, -0.1]; MAX_QUEUED_FRAMES + 100]);
        assert_eq!(mixer.buffered().0, RECOVERY_QUEUED_FRAMES);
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
    fn voice_processing_off_is_sample_exact() {
        let input = vec![[0.25, 0.25], [-0.5, -0.5]];
        assert_eq!(
            VoiceProcessor::new(VoiceProcessing::Off).process(&input),
            input
        );
    }
}
