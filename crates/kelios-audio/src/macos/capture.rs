use super::*;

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
        && let Ok(capture) = spawn_microphone_capture(
            sources.mic_device,
            mixer.clone(),
            stop.clone(),
            paused.clone(),
            mic_level,
            sources.voice_processing,
        )
    {
        joins.extend(capture.joins);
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

pub fn spawn_microphone_capture(
    device: Option<String>,
    mixer: Arc<Mutex<Mixer>>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    mic_level: SharedLevel,
    voice_processing: VoiceProcessing,
) -> anyhow::Result<MicrophoneCapture> {
    Ok(MicrophoneCapture {
        joins: spawn_mic_thread(device, mixer, stop, paused, mic_level, voice_processing)
            .into_iter()
            .collect(),
        health: VoiceProcessingHealth::default(),
    })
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
