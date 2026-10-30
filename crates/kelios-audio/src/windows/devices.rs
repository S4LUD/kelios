use super::*;

/// Which sources to capture. `None` device IDs mean the Windows default
/// for that direction; stale IDs fall back to the default, never an error.
#[derive(Debug, Clone, Default)]
pub struct AudioSources {
    pub system: bool,
    pub mic: bool,
    pub system_device: Option<String>,
    pub mic_device: Option<String>,
    pub voice_processing: VoiceProcessing,
}

/// A selectable audio endpoint.
#[derive(Debug, Clone)]
pub struct AudioDevice {
    /// Stable endpoint ID for capture selection.
    pub id: String,
    /// Human label, e.g. "Speakers (Wuzhi Audio)".
    pub name: String,
}

/// Lists active render (speakers) and capture (mic) endpoints.
///
/// Never fails: unavailable enumeration yields empty vecs and the UI
/// falls back to a "System default" choice.
pub fn list_devices() -> (Vec<AudioDevice>, Vec<AudioDevice>) {
    let _apartment = EnumerationApartment::new();
    (
        endpoints(&Direction::Render).unwrap_or_default(),
        endpoints(&Direction::Capture).unwrap_or_default(),
    )
}

/// Unlike the compatibility facade, an enumeration failure is not a successful
/// empty inventory. Refresh clients can retain their last good snapshot.
pub fn try_list_devices() -> anyhow::Result<(Vec<AudioDevice>, Vec<AudioDevice>)> {
    let _apartment = EnumerationApartment::new();
    Ok((endpoints(&Direction::Render)?, endpoints(&Direction::Capture)?))
}
struct EnumerationApartment(bool);
impl EnumerationApartment {
    fn new() -> Self { Self(wasapi::initialize_mta().is_ok()) }
}
impl Drop for EnumerationApartment {
    fn drop(&mut self) { if self.0 { wasapi::deinitialize(); } }
}
fn endpoints(direction: &Direction) -> anyhow::Result<Vec<AudioDevice>> {
    let enumerator = DeviceEnumerator::new()?;
    let collection = enumerator.get_device_collection(direction)?;
    let count = collection.get_nbr_devices()?;
    let mut out = Vec::new();
    for i in 0..count {
        let device = collection.get_device_at_index(i)?;
        out.push(AudioDevice { id: device.get_id()?, name: device.get_friendlyname()? });
    }
    out.sort_by(|a,b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(||a.id.cmp(&b.id)));
    let mut seen=std::collections::HashSet::new();
    out.retain(|device|seen.insert(device.id.clone()));
    Ok(out)
}

/// Samples the microphone for `millis` ms and returns the peak level
/// 0.0–1.0 (0 on any failure: no device, busy, unsupported format).
///
/// Blocking, single-threaded, self-contained: opens the endpoint (default
/// or explicit ID with default fallback), captures, stops. Shared-mode
/// capture coexists with an in-progress recording, so the settings meter
/// stays live while recording too.
pub fn sample_input_level(device_id: Option<&str>, millis: u64) -> f32 {
    // COM on this thread; harmless when already initialized.
    let _ = wasapi::initialize_mta();
    let level = sample_inner(device_id, millis);
    level.unwrap_or(0.0).clamp(0.0, 1.0)
}

fn sample_inner(device_id: Option<&str>, millis: u64) -> anyhow::Result<f32> {
    use anyhow::Context;
    let enumerator = DeviceEnumerator::new().context("no audio device enumerator")?;
    let device = match device_id.filter(|s| !s.is_empty()) {
        Some(id) => enumerator
            .get_device(id)
            .or_else(|_| enumerator.get_default_device(&Direction::Capture))?,
        None => enumerator.get_default_device(&Direction::Capture)?,
    };
    let mut client = device.get_iaudioclient().context("no audio client")?;
    let desired = WaveFormat::new(32, 32, &SampleType::Float, MIX_RATE as usize, 2, None);
    let (_def, min) = client.get_device_period().context("no device period")?;
    let mode = StreamMode::PollingShared {
        autoconvert: true,
        buffer_duration_hns: min,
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
    let capture: AudioCaptureClient = client
        .get_audiocaptureclient()
        .context("no capture client")?;
    client.start_stream().context("stream start failed")?;
    let deadline = std::time::Instant::now() + Duration::from_millis(millis.max(20));
    let mut bytes: VecDeque<u8> = VecDeque::new();
    while std::time::Instant::now() < deadline {
        let _ = capture.read_from_device_to_deque(&mut bytes);
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = client.stop_stream();
    let whole = bytes.len() / blockalign;
    if whole == 0 {
        return Ok(0.0);
    }
    let contiguous = bytes.make_contiguous();
    let mono = to_mono_48k(
        &contiguous[..whole * blockalign],
        channels,
        rate,
        kind,
        bits,
    );
    Ok(mono.iter().fold(0.0f32, |a, &b| a.max(b.abs())))
}

/// A persistent microphone meter. The WASAPI endpoint lives entirely on its
/// worker thread; callers only perform a lock-free read of the latest value.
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
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
        self.level.store(0.0f32.to_bits(), Ordering::Relaxed);
    }
}

impl Drop for MicMeterHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Opens one long-lived WASAPI capture stream and keeps it alive until the
/// handle is stopped. Device failures are retried so unplugging a microphone
/// does not permanently kill the meter.
pub fn spawn_mic_meter(device_id: Option<String>) -> anyhow::Result<MicMeterHandle> {
    use anyhow::Context;

    let level = shared_level();
    let stop = Arc::new(AtomicBool::new(false));
    let worker_level = level.clone();
    let worker_stop = stop.clone();
    let join = std::thread::Builder::new()
        .name("kelios-mic-meter".into())
        .spawn(move || {
            while !worker_stop.load(Ordering::Relaxed) {
                if let Err(err) = meter_session(
                    device_id.as_deref(),
                    worker_level.clone(),
                    worker_stop.clone(),
                ) {
                    worker_level.store(0.0f32.to_bits(), Ordering::Relaxed);
                    if !worker_stop.load(Ordering::Relaxed) {
                        warn!("microphone meter unavailable, retrying: {err:#}");
                    }
                }
                // Stop-aware retry delay, bounded so shutdown remains quick.
                for _ in 0..10 {
                    if worker_stop.load(Ordering::Relaxed) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        })
        .context("failed to spawn microphone meter thread")?;

    Ok(MicMeterHandle {
        level,
        stop,
        join: Some(join),
    })
}

pub(super) fn push_capped_scaled(
    queue: &mut VecDeque<StereoFrame>,
    samples: &[StereoFrame],
    gain: f32,
) {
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

/// Opens a persistent WASAPI loopback stream for the selected render
/// endpoint. It shares the same lock-free display level as recording capture,
/// while discarding sample data after metering.
pub fn spawn_system_meter(device_id: Option<String>) -> anyhow::Result<MicMeterHandle> {
    use anyhow::Context;

    let level = shared_level();
    let stop = Arc::new(AtomicBool::new(false));
    let worker_level = level.clone();
    let worker_stop = stop.clone();
    let join = std::thread::Builder::new()
        .name("kelios-system-meter".into())
        .spawn(move || {
            capture_with_retry(CaptureContext {
                endpoint: Direction::Render,
                loopback: true,
                device_id,
                mixer: Arc::new(Mutex::new(Mixer::new(true, false))),
                stop: worker_stop,
                paused: Arc::new(AtomicBool::new(false)),
                level: Some(worker_level),
                strict_device: false, error: None,
            });
        })
        .context("failed to spawn system audio meter thread")?;

    Ok(MicMeterHandle {
        level,
        stop,
        join: Some(join),
    })
}

fn meter_session(
    device_id: Option<&str>,
    level: SharedLevel,
    stop: Arc<AtomicBool>,
) -> anyhow::Result<()> {
    use anyhow::Context;

    let _ = wasapi::initialize_mta();
    let enumerator = DeviceEnumerator::new().context("no audio device enumerator")?;
    let device = match device_id.filter(|s| !s.is_empty()) {
        Some(id) => enumerator
            .get_device(id)
            .or_else(|_| enumerator.get_default_device(&Direction::Capture))?,
        None => enumerator.get_default_device(&Direction::Capture)?,
    };
    let mut client = device.get_iaudioclient().context("no audio client")?;
    let desired = WaveFormat::new(32, 32, &SampleType::Float, MIX_RATE as usize, 2, None);
    let (_default_period, min_period) = client.get_device_period().context("no device period")?;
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
        let format = (
            mix.get_nchannels(),
            mix.get_samplespersec(),
            mix.get_subformat().unwrap_or(SampleType::Float),
            mix.get_bitspersample(),
        );
        client
            .initialize_client(&mix, &Direction::Capture, &mode)
            .context("microphone meter client init failed")?;
        format
    };
    let (channels, rate, kind, bits) = delivered;
    let blockalign = (channels as usize * (bits as usize / 8)).max(1);
    let capture: AudioCaptureClient = client
        .get_audiocaptureclient()
        .context("no microphone capture client")?;
    let event = client
        .set_get_eventhandle()
        .context("no microphone meter event")?;
    client
        .start_stream()
        .context("microphone meter stream start failed")?;
    info!("microphone meter live: {channels}ch @{rate}Hz ({bits}-bit)");

    let mut bytes = VecDeque::with_capacity(1 << 16);
    let mut failures = 0u32;
    while !stop.load(Ordering::Relaxed) {
        if event.wait_for_event(100).is_err() {
            update_level(&level, 0.0);
            continue;
        }
        let mut read_any = false;
        loop {
            match capture.get_next_packet_size() {
                Ok(Some(frames)) if frames > 0 => {
                    if capture.read_from_device_to_deque(&mut bytes).is_err() {
                        failures += 1;
                        break;
                    }
                    failures = 0;
                    read_any = true;
                }
                Ok(_) => break,
                Err(_) => {
                    failures += 1;
                    break;
                }
            }
        }
        if failures > 20 {
            let _ = client.stop_stream();
            anyhow::bail!("microphone stopped responding");
        }
        let whole = bytes.len() / blockalign;
        if read_any && whole > 0 {
            let take = whole * blockalign;
            let chunk: Vec<u8> = bytes.drain(..take).collect();
            let mono = to_mono_48k(&chunk, channels, rate, kind, bits);
            let peak = mono
                .iter()
                .fold(0.0f32, |value, sample| value.max(sample.abs()));
            update_level(&level, peak);
        } else {
            update_level(&level, 0.0);
        }
    }
    let _ = client.stop_stream();
    level.store(0.0f32.to_bits(), Ordering::Relaxed);
    info!("microphone meter stopped");
    Ok(())
}
