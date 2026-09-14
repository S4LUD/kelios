use super::*;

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
pub(super) fn capture_with_retry(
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
