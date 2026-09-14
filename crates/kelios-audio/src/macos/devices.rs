use super::*;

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
