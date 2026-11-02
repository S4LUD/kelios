// Temporary, user-initiated microphone recording. No project or disk file.
#[derive(Default)]
struct MicrophoneTestService(Mutex<Option<MicrophoneTestTask>>);
struct MicrophoneTestTask {
    id: String,
    stop: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    result: Arc<Mutex<MicrophoneTestResult>>,
}
#[derive(Default)]
struct MicrophoneTestResult {
    phase: &'static str,
    elapsed_ms: u64,
    error: Option<String>,
    wav: Option<Vec<u8>>,
}
#[derive(Serialize)]
struct MicrophoneTestStatus {
    phase: &'static str,
    elapsed_ms: u64,
    error: Option<String>,
}
struct MicrophoneTestCapture {
    stop: Arc<AtomicBool>,
    joins: Vec<JoinHandle<()>>,
}
impl Drop for MicrophoneTestCapture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        for thread in self.joins.drain(..) {
            let _ = thread.join();
        }
    }
}
impl MicrophoneTestService {
    fn active(&self) -> bool {
        self.0
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|task| !task.finished.load(Ordering::Acquire))
    }
}
impl Drop for MicrophoneTestTask {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        self.stop.store(true, Ordering::Release);
    }
}

#[tauri::command]
fn begin_microphone_test(
    id: String,
    device: Option<String>,
    gain: f32,
    mode: String,
    backend: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: State<AppState>,
) -> OpResult<String> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted main window required.");
    }
    if uuid::Uuid::parse_str(&id).is_err() {
        return OpResult::err("Invalid microphone test request.");
    }
    if !gain.is_finite() || !(0.0..=2.0).contains(&gain) {
        return OpResult::err("Invalid microphone volume.");
    }
    let mode = match mode.as_str() {
        "off" => kelios_audio::VoiceProcessing::Off,
        "standard" => kelios_audio::VoiceProcessing::Standard,
        "studio" => kelios_audio::VoiceProcessing::Studio,
        _ => return OpResult::err("Invalid voice processing mode."),
    };
    let backend = match kelios_audio::NoiseSuppression::from_id(&backend) {
        Some(model) => model,
        None => return OpResult::err("Choose a supported noise suppression model."),
    };
    let recording = state.0.lock().unwrap();
    if recording.is_some() || RECORDING_STORAGE.lock().unwrap().is_some() {
        return OpResult::err("Finish recording before testing your microphone.");
    }
    let service = app.state::<MicrophoneTestService>();
    let mut current = service.0.lock().unwrap();
    if current
        .as_ref()
        .is_some_and(|t| !t.finished.load(Ordering::Acquire))
    {
        return OpResult::err("The previous microphone test is still stopping.");
    }
    let stop = Arc::new(AtomicBool::new(false));
    let cancel = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let result = Arc::new(Mutex::new(MicrophoneTestResult {
        phase: "starting",
        ..Default::default()
    }));
    *current = Some(MicrophoneTestTask {
        id: id.clone(),
        stop: stop.clone(),
        cancel: cancel.clone(),
        finished: finished.clone(),
        result: result.clone(),
    });
    let _ = state.2.lock().unwrap().pause();
    let worker_app = app.clone();
    let worker = std::thread::Builder::new()
        .name("kelios-microphone-test".into())
        .spawn(move || {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_microphone_test(device, gain, mode, backend, &stop, &cancel, &result)
            }));
            let mut clip = result.lock().unwrap();
            match outcome {
                Ok(Ok(wav)) if !cancel.load(Ordering::Acquire) => {
                    clip.phase = "ready";
                    clip.wav = Some(wav);
                }
                Ok(Err(error)) if !cancel.load(Ordering::Acquire) => {
                    record_release_error(&error);
                    clip.phase = "error";
                    clip.error = Some(error);
                }
                Err(_) if !cancel.load(Ordering::Acquire) => {
                    let msg = String::from("Microphone test failed. Please try again.");
                    record_release_error(&msg);
                    clip.phase = "error";
                    clip.error = Some(msg);
                }
                _ => {
                    clip.phase = "cancelled";
                    clip.wav = None;
                }
            }
            drop(clip);
            let state = worker_app.state::<AppState>();
            let recording = state.0.lock().unwrap();
            if recording.is_none() {
                let _ = state.2.lock().unwrap().resume();
            }
            finished.store(true, Ordering::Release);
        });
    if let Err(error) = worker {
        current.take();
        let _ = state.2.lock().unwrap().resume();
        return OpResult::err(format!("Could not start microphone test: {error}"));
    }
    OpResult::ok(id)
}

#[cfg(target_os = "windows")]
fn run_microphone_test(
    device: Option<String>,
    gain: f32,
    mode: kelios_audio::VoiceProcessing,
    backend: kelios_audio::NoiseSuppression,
    stop: &Arc<AtomicBool>,
    cancel: &Arc<AtomicBool>,
    result: &Arc<Mutex<MicrophoneTestResult>>,
) -> Result<Vec<u8>, String> {
    if device
        .as_ref()
        .filter(|value| !value.is_empty())
        .is_some_and(|selected| {
            !kelios_audio::list_devices()
                .1
                .iter()
                .any(|item| &item.id == selected)
        })
    {
        return Err("The selected microphone is unavailable. Choose another source.".into());
    }
    let mut mixer = kelios_audio::Mixer::new(false, true);
    mixer.set_input_gains(1.0, gain);
    let mixer = Arc::new(Mutex::new(mixer));
    let capture = kelios_audio::spawn_microphone_capture(
        device,
        mixer.clone(),
        stop.clone(),
        Arc::new(AtomicBool::new(false)),
        kelios_audio::shared_level(),
        kelios_audio::VoiceProcessing::Off,
    )
    .map_err(|e| format!("Could not open microphone: {e:#}"))?;
    let capture_health = capture.health;
    let owned_capture = MicrophoneTestCapture {
        stop: stop.clone(),
        joins: capture.joins,
    };
    let start = std::time::Instant::now();
    result.lock().unwrap().phase = "recording";
    let mut frames = Vec::with_capacity(48_000 * 30);
    while !stop.load(Ordering::Acquire)
        && !cancel.load(Ordering::Acquire)
        && start.elapsed().as_secs() < 30
    {
        std::thread::sleep(std::time::Duration::from_millis(20));
        let mut mix = mixer.lock().unwrap();
        let count = mix.buffered().1.min(48_000 * 30 - frames.len());
        if let Some((_, mic)) = mix.pop_stems(count) {
            frames.extend(mic);
        }
        result.lock().unwrap().elapsed_ms = frames.len() as u64 * 1000 / 48_000;
        if frames.is_empty() && start.elapsed().as_secs() >= 2 {
            break;
        }
    }
    stop.store(true, Ordering::Release);
    drop(owned_capture);
    if cancel.load(Ordering::Acquire) {
        return Err("Audio test cancelled".into());
    }
    if let Some(error) = capture_health.failure() {
        return Err(error);
    }
    let mut mix = mixer.lock().unwrap();
    let count = mix.buffered().1.min(48_000 * 30 - frames.len());
    if let Some((_, mic)) = mix.pop_stems(count) {
        frames.extend(mic);
    }
    drop(mix);
    if frames.is_empty() {
        return Err("The microphone did not provide any audio. Check your microphone permissions and source.".into());
    }
    result.lock().unwrap().phase = "processing";
    let frames = kelios_audio::process_microphone_sample(&frames, mode, backend, cancel)
        .map_err(|e| format!("Could not process the audio test: {e:#}"))?;
    // Mono PCM16 keeps temporary playback payload small; no files are written.
    let size = (frames.len() * 2) as u32;
    let mut wav = Vec::with_capacity(size as usize + 44);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(size + 36).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&48_000u32.to_le_bytes());
    wav.extend_from_slice(&96_000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&size.to_le_bytes());
    for frame in frames {
        wav.extend_from_slice(
            &((frame[0].clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes(),
        );
    }
    Ok(wav)
}

#[cfg(not(target_os = "windows"))]
fn run_microphone_test(
    _: Option<String>,
    _: f32,
    _: kelios_audio::VoiceProcessing,
    _: kelios_audio::NoiseSuppression,
    _: &Arc<AtomicBool>,
    _: &Arc<AtomicBool>,
    _: &Arc<Mutex<MicrophoneTestResult>>,
) -> Result<Vec<u8>, String> {
    Err("Microphone test is available on Windows.".into())
}

fn with_microphone_test<T: Serialize>(
    app: &tauri::AppHandle,
    id: &str,
    action: impl FnOnce(&MicrophoneTestTask) -> OpResult<T>,
) -> OpResult<T> {
    let service = app.state::<MicrophoneTestService>();
    let current = service.0.lock().unwrap();
    match current.as_ref().filter(|task| task.id == id) {
        Some(task) => action(task),
        None => OpResult::err("This microphone test has ended."),
    }
}
#[tauri::command]
fn stop_microphone_test(
    id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted main window required.");
    }
    with_microphone_test(&app, &id, |task| {
        task.stop.store(true, Ordering::Release);
        OpResult::ok(())
    })
}
#[tauri::command]
fn cancel_microphone_test(
    id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted main window required.");
    }
    with_microphone_test(&app, &id, |task| {
        task.cancel.store(true, Ordering::Release);
        task.stop.store(true, Ordering::Release);
        task.result.lock().unwrap().wav = None;
        OpResult::ok(())
    })
}
#[tauri::command]
fn get_microphone_test(
    id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<MicrophoneTestStatus> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted main window required.");
    }
    with_microphone_test(&app, &id, |task| {
        let result = task.result.lock().unwrap();
        OpResult::ok(MicrophoneTestStatus {
            phase: result.phase,
            elapsed_ms: result.elapsed_ms,
            error: result.error.clone(),
        })
    })
}
#[tauri::command]
fn take_microphone_test_audio(
    id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<String> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted main window required.");
    }
    use base64::Engine;
    with_microphone_test(&app, &id, |task| {
        match task.result.lock().unwrap().wav.take() {
            Some(wav) => OpResult::ok(base64::engine::general_purpose::STANDARD.encode(wav)),
            None => OpResult::err("Audio test is not ready."),
        }
    })
}

#[cfg(test)]
mod microphone_test_tests {
    use super::*;
    fn task() -> MicrophoneTestTask {
        MicrophoneTestTask {
            id: uuid::Uuid::new_v4().to_string(),
            stop: Arc::new(AtomicBool::new(false)),
            cancel: Arc::new(AtomicBool::new(false)),
            finished: Arc::new(AtomicBool::new(false)),
            result: Arc::new(Mutex::new(MicrophoneTestResult::default())),
        }
    }
    #[test]
    fn dropping_a_test_cancels_only_its_owned_capture() {
        let first = task();
        let second = task();
        let stop = first.stop.clone();
        let cancel = first.cancel.clone();
        drop(first);
        assert!(stop.load(Ordering::Acquire));
        assert!(cancel.load(Ordering::Acquire));
        assert!(!second.stop.load(Ordering::Acquire));
        assert!(!second.cancel.load(Ordering::Acquire));
    }
    #[test]
    fn recording_and_processing_block_another_capture_but_ready_does_not() {
        let task = task();
        let finished = task.finished.clone();
        let service = MicrophoneTestService(Mutex::new(Some(task)));
        assert!(service.active());
        finished.store(true, Ordering::Release);
        assert!(!service.active());
    }
    #[test]
    fn capture_scope_stops_and_joins_even_during_unwinding() {
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = stop.clone();
        let joined = Arc::new(AtomicBool::new(false));
        let worker_joined = joined.clone();
        let worker = std::thread::spawn(move || {
            while !worker_stop.load(Ordering::Acquire) {
                std::thread::yield_now();
            }
            worker_joined.store(true, Ordering::Release);
        });
        let scope = MicrophoneTestCapture {
            stop: stop.clone(),
            joins: vec![worker],
        };
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _owned = scope;
            panic!("test owned capture cleanup");
        }));
        assert!(stop.load(Ordering::Acquire));
        assert!(joined.load(Ordering::Acquire));
    }
}
