use super::*;

#[derive(Clone)]
pub(super) struct CaptureContext {
    pub(super) endpoint: Direction,
    pub(super) loopback: bool,
    pub(super) device_id: Option<String>,
    pub(super) mixer: Arc<Mutex<Mixer>>,
    pub(super) stop: Arc<AtomicBool>,
    pub(super) paused: Arc<AtomicBool>,
    pub(super) level: Option<SharedLevel>,
    pub(super) strict_device: bool,
    pub(super) error: Option<Arc<Mutex<Option<String>>>>,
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
                        strict_device: false, error: None,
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

pub struct LiveAudioCapture {
    pub joins:Vec<JoinHandle<()>>,
    pub microphone_error:Arc<Mutex<Option<String>>>,
    pub system_error:Arc<Mutex<Option<String>>>,
}

/// Independent utility capture preserves explicitly selected device identity.
/// Disconnects are reported while reconnecting; they never select a different
/// microphone as a fallback. Ordinary recording keeps its existing policy.
pub fn spawn_live_audio_capture(
    sources:AudioSources,mixer:Arc<Mutex<Mixer>>,stop:Arc<AtomicBool>,paused:Arc<AtomicBool>,
    mic_level:SharedLevel,system_level:SharedLevel,
)->anyhow::Result<LiveAudioCapture> {
    let microphone_error=Arc::new(Mutex::new(None));let system_error=Arc::new(Mutex::new(None));let mut joins=Vec::new();
    for (enabled,endpoint,loopback,device_id,level,error) in [
        (sources.system,Direction::Render,true,sources.system_device,system_level,system_error.clone()),
        (sources.mic,Direction::Capture,false,sources.mic_device,mic_level,microphone_error.clone()),
    ] {
        if !enabled{continue;}
        let context=CaptureContext{endpoint,loopback,device_id,mixer:mixer.clone(),stop:stop.clone(),paused:paused.clone(),level:Some(level),strict_device:true,error:Some(error)};
        match std::thread::Builder::new().name(if loopback{"kelios-transcript-system"}else{"kelios-transcript-mic"}.into())
            .spawn(move||capture_with_retry(context)) {
            Ok(join)=>joins.push(join),Err(error)=>{stop.store(true,Ordering::Release);for join in joins {let _=join.join();}return Err(error.into());}
        }
    }
    Ok(LiveAudioCapture{joins,microphone_error,system_error})
}

/// Capture is always raw; the selected processing mode is applied after Stop.
pub fn spawn_microphone_capture(
    device: Option<String>,
    mixer: Arc<Mutex<Mixer>>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    mic_level: SharedLevel,
    _voice_processing: VoiceProcessing,
) -> anyhow::Result<MicrophoneCapture> {
    use anyhow::Context;
    let join = std::thread::Builder::new()
        .name("kelios-audio-mic".into())
        .spawn(move || {
            capture_with_retry(CaptureContext {
                endpoint: Direction::Capture, loopback: false,
                device_id: device, mixer, stop, paused, level: Some(mic_level),
                strict_device: false, error: None,
            });
        }).context("failed to spawn microphone capture thread")?;
    Ok(MicrophoneCapture { joins: vec![join], health: VoiceProcessingHealth::default() })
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
        if !context.stop.load(Ordering::Relaxed) {
            if let Some(error)=&context.error {*error.lock().unwrap()=Some(if context.loopback {
                "Meeting audio is unavailable. Reconnecting…"
            }else{"Microphone is unavailable. Reconnecting…"}.into());}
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
    // Every worker owns its COM apartment.
    let _ = wasapi::initialize_mta();
    let enumerator = DeviceEnumerator::new().context("no audio device enumerator")?;
    let device = match device_id.as_deref().filter(|s| !s.is_empty()) {
        Some(id) => match enumerator.get_device(id) {
            Ok(d) => {
                info!("audio: using selected endpoint");
                d
            }
            Err(_) if context.strict_device => anyhow::bail!("The selected audio device is disconnected"),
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
    if let Some(error)=&context.error {*error.lock().unwrap()=None;}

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
