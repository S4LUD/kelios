use super::*;

#[derive(Clone)]
pub(super) struct VoiceQueue {
    sender: Sender<Vec<StereoFrame>>,
    stale: Receiver<Vec<StereoFrame>>,
    health: VoiceProcessingHealth,
}

#[derive(Clone)]
pub(super) struct CaptureContext {
    pub(super) endpoint: Direction,
    pub(super) loopback: bool,
    pub(super) device_id: Option<String>,
    pub(super) mixer: Arc<Mutex<Mixer>>,
    pub(super) stop: Arc<AtomicBool>,
    pub(super) paused: Arc<AtomicBool>,
    pub(super) level: Option<SharedLevel>,
    pub(super) voice_queue: Option<VoiceQueue>,
}

impl VoiceQueue {
    pub(super) fn new(
        sender: Sender<Vec<StereoFrame>>,
        stale: Receiver<Vec<StereoFrame>>,
        health: VoiceProcessingHealth,
    ) -> Self {
        Self {
            sender,
            stale,
            health,
        }
    }

    /// Keeps the newest microphone audio when the worker falls behind. The
    /// media-clock writer supplies silence for the discarded stale duration,
    /// while the worker temporarily bypasses RNNoise to catch back up.
    pub(super) fn send_latest(&self, frames: Vec<StereoFrame>) -> bool {
        match self.sender.try_send(frames) {
            Ok(()) => true,
            Err(TrySendError::Disconnected(_)) => false,
            Err(TrySendError::Full(frames)) => {
                let dropped = self.stale.try_recv().ok();
                if let Some(dropped) = dropped {
                    self.health.report_overload(dropped.len());
                }
                match self.sender.try_send(frames) {
                    Ok(()) => true,
                    Err(TrySendError::Disconnected(_)) => false,
                    Err(TrySendError::Full(frames)) => {
                        self.health.report_overload(frames.len());
                        true
                    }
                }
            }
        }
    }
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
                    capture_with_retry(CaptureContext {
                        endpoint: Direction::Render,
                        loopback: true,
                        device_id: device,
                        mixer,
                        stop,
                        paused,
                        level: Some(system_level),
                        voice_queue: None,
                    });
                })
                .expect("failed to spawn system audio thread"),
        );
    }
    if sources.mic {
        match spawn_microphone_capture(
            sources.mic_device,
            mixer,
            stop,
            paused,
            mic_level,
            sources.voice_processing,
        ) {
            Ok(capture) => joins.extend(capture.joins),
            Err(error) => warn!("could not start microphone capture: {error:#}"),
        }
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
    use anyhow::Context;
    let health = VoiceProcessingHealth::default();
    if voice_processing == VoiceProcessing::Off {
        let join = std::thread::Builder::new()
            .name("kelios-audio-mic".into())
            .spawn(move || {
                capture_with_retry(CaptureContext {
                    endpoint: Direction::Capture,
                    loopback: false,
                    device_id: device,
                    mixer,
                    stop,
                    paused,
                    level: Some(mic_level),
                    voice_queue: None,
                });
            })
            .context("failed to spawn microphone capture thread")?;
        return Ok(MicrophoneCapture {
            joins: vec![join],
            health,
        });
    }
    let (voice_tx, voice_rx) = bounded::<Vec<StereoFrame>>(VOICE_QUEUE_CAPACITY);
    let voice_queue = VoiceQueue::new(voice_tx, voice_rx.clone(), health.clone());
    let capture_mixer = mixer.clone();
    let processing_mixer = mixer.clone();
    let capture_stop = stop.clone();
    let capture_paused = paused.clone();
    let processing_health = health.clone();
    let processing_join = std::thread::Builder::new()
        .name("kelios-voice-processing".into())
        .spawn(move || {
            let monitored_health = processing_health.clone();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_voice_processing(
                    voice_rx,
                    processing_mixer,
                    stop,
                    paused,
                    mic_level,
                    voice_processing,
                    processing_health,
                );
            }));
            if result.is_err() {
                monitored_health.report_failure("Microphone cleanup worker stopped unexpectedly.");
            }
        })
        .context("failed to spawn microphone cleanup thread")?;
    let capture_join = match std::thread::Builder::new()
        .name("kelios-audio-mic".into())
        .spawn(move || {
            capture_with_retry(CaptureContext {
                endpoint: Direction::Capture,
                loopback: false,
                device_id: device,
                mixer: capture_mixer,
                stop: capture_stop,
                paused: capture_paused,
                level: None,
                voice_queue: Some(voice_queue),
            });
        }) {
        Ok(join) => join,
        Err(error) => {
            let _ = processing_join.join();
            return Err(error).context("failed to spawn microphone capture thread");
        }
    };
    Ok(MicrophoneCapture {
        // Join capture first so the sender disconnects, then let cleanup drain.
        joins: vec![capture_join, processing_join],
        health,
    })
}

/// Keeps a requested source alive across endpoint invalidation, default-device
/// changes, sleep/resume, and USB reconnects.
pub(super) fn capture_with_retry(context: CaptureContext) {
    while !context.stop.load(Ordering::Relaxed) {
        if let Err(err) = capture_loop(&context)
            && !context.stop.load(Ordering::Relaxed)
        {
            warn!(
                "{} audio unavailable, retrying: {err:#}",
                if context.loopback {
                    "system"
                } else {
                    "microphone"
                }
            );
        }
        if let Some(level) = &context.level {
            level.store(0.0f32.to_bits(), Ordering::Relaxed);
        }
        for _ in 0..10 {
            if context.stop.load(Ordering::Relaxed) {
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
fn capture_loop(context: &CaptureContext) -> anyhow::Result<()> {
    use anyhow::Context;
    let endpoint = context.endpoint;
    let loopback = context.loopback;
    let device_id = &context.device_id;
    let mixer = &context.mixer;
    let stop = &context.stop;
    let paused = &context.paused;
    let level = &context.level;
    let voice_queue = &context.voice_queue;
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
                } else if let Some(voice_queue) = voice_queue {
                    if !voice_queue.send_latest(converted) {
                        return Ok(());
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

pub(super) fn run_voice_processing(
    input: Receiver<Vec<StereoFrame>>,
    mixer: Arc<Mutex<Mixer>>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    level: SharedLevel,
    mode: VoiceProcessing,
    health: VoiceProcessingHealth,
) {
    let mut processor = VoiceProcessor::new(mode);
    let mut was_paused = false;
    let mut overload_generation = health.overload_generation();
    let mut bypass_frames = 0usize;
    loop {
        let stopping = stop.load(Ordering::Acquire);
        if paused.load(Ordering::Relaxed) && !stopping {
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
        let current_generation = health.overload_generation();
        if current_generation != overload_generation {
            overload_generation = current_generation;
            bypass_frames = MIX_RATE as usize * 2;
            processor.reset();
        }
        let processed = if bypass_frames > 0 {
            bypass_frames = bypass_frames.saturating_sub(chunk.len());
            chunk
        } else {
            processor.process(&chunk)
        };
        deliver_processed(&mixer, &level, &processed);
    }
    if !paused.load(Ordering::Relaxed) && bypass_frames == 0 {
        let tail = processor.finish();
        deliver_processed(&mixer, &level, &tail);
    }
    level.store(0.0f32.to_bits(), Ordering::Relaxed);
}

fn deliver_processed(mixer: &Arc<Mutex<Mixer>>, level: &SharedLevel, frames: &[StereoFrame]) {
    if frames.is_empty() {
        return;
    }
    let peak = frames
        .iter()
        .flat_map(|frame| frame.iter())
        .fold(0.0f32, |value, sample| value.max(sample.abs()));
    update_level(level, peak);
    mixer.lock().unwrap().push_mic(frames);
}
