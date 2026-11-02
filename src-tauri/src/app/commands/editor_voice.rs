struct VoiceTemporary {
    root: PathBuf,
}
impl Drop for VoiceTemporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
struct VoiceJob {
    id: String,
    revision: EditorRevision,
    output_path: String,
    track: String,
    asset: String,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU64>,
    temporary: Arc<VoiceTemporary>,
    outcome: Arc<Mutex<Option<Result<(), String>>>>,
    preview_start: f64,
    preview_duration: f64,
}
fn voice_job_slot() -> &'static Mutex<Option<VoiceJob>> {
    static JOB: std::sync::OnceLock<Mutex<Option<VoiceJob>>> = std::sync::OnceLock::new();
    JOB.get_or_init(|| Mutex::new(None))
}
#[derive(Serialize)]
struct VoiceStatus {
    state: String,
    progress: u64,
    error: Option<String>,
}
#[tauri::command]
async fn begin_editor_voice(
    track_id: String,
    backend: String,
    mode: String,
    expected_revision: EditorRevision,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<String> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    if let Err(e) = native_feature_access(&app)
        .await
        .require(feature_policy::Feature::CreatorTools)
    {
        return OpResult::err(e);
    }
    let backend = match kelios_audio::NoiseSuppression::from_id(&backend) {
        Some(b) => b,
        None => return OpResult::err("Choose RNNoise or DeepFilterNet3."),
    };
    let mode = match mode.as_str() {
        "standard" => kelios_audio::VoiceProcessing::Standard,
        "studio" => kelios_audio::VoiceProcessing::Studio,
        _ => return OpResult::err("Choose Standard or Studio."),
    };
    let state = app.state::<AppState>();
    let current = {
        let _coordinator = state.20.lock().unwrap();
        match state.10.lock().unwrap().clone() {
            Some(s) => s,
            None => return OpResult::err("Open a project first."),
        }
    };
    if let Err(e) = expected_revision.require_current(&current.edit_revision) {
        return OpResult::err(e);
    }
    let Some(track) = current.project.tracks.iter().find(|t| {
        t.id == track_id
            && matches!(
                t.kind,
                TrackKind::Microphone | TrackKind::Audio | TrackKind::GeneratedVoice
            )
    }) else {
        return OpResult::err("Choose a voice audio track, not system audio or music.");
    };
    let Some(clip) = track.clips.first() else {
        return OpResult::err("This track has no audio clips.");
    };
    if track.clips.iter().any(|c| c.asset_id != clip.asset_id) {
        return OpResult::err(
            "This track contains several source assets. Enhance them individually in separate tracks.",
        );
    }
    let asset = clip.asset_id.clone();
    let ticks = f64::from(current.project.timebase.ticks_per_second);
    let preview_start = clip.source_start_ticks as f64 / ticks;
    let preview_duration = (clip.source_duration_ticks() as f64 / ticks).min(10.);
    let mut slot = voice_job_slot().lock().unwrap();
    if slot
        .as_ref()
        .is_some_and(|j| j.outcome.lock().unwrap().is_none())
    {
        return OpResult::err("A voice enhancement is running. Cancel it before starting another.");
    }
    let id = uuid::Uuid::new_v4().to_string();
    let root = std::env::temp_dir().join(format!("kelios-editor-voice-{id}"));
    if std::fs::create_dir(&root).is_err() {
        return OpResult::err("Could not create temporary audio storage.");
    }
    let temporary = Arc::new(VoiceTemporary { root });
    let cancel = Arc::new(AtomicBool::new(false));
    let progress = Arc::new(AtomicU64::new(0));
    let outcome = Arc::new(Mutex::new(None));
    *slot = Some(VoiceJob {
        id: id.clone(),
        revision: expected_revision,
        output_path: current.output_path.clone(),
        track: track_id,
        asset: asset.clone(),
        cancel: cancel.clone(),
        progress: progress.clone(),
        temporary: temporary.clone(),
        outcome: outcome.clone(),
        preview_start,
        preview_duration,
    });
    drop(slot);
    let worker_id = id.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<(), String> {
                let root = Path::new(&current.output_path)
                    .canonicalize()
                    .map_err(|_| "Project is unavailable.")?;
                if !root.is_dir() {
                    return Err("Import this recording into a project before enhancement.".into());
                }
                let source = current
                    .project
                    .assets
                    .iter()
                    .find(|a| a.id == asset)
                    .ok_or("Audio asset is unavailable.")?;
                let path = editor_scoped_path(&root, &source.relative_path, false)?;
                let mut options = OpenOptions::new();
                options.read(true);
                #[cfg(windows)]
                {
                    use std::os::windows::fs::OpenOptionsExt;
                    options.share_mode(1).custom_flags(0x00200000);
                }
                let lease = options
                    .open(&path)
                    .map_err(|_| "Audio source is busy or unavailable.")?;
                if editor_is_link(
                    &lease
                        .metadata()
                        .map_err(|_| "Audio source is unavailable.")?,
                ) {
                    return Err("Linked audio is not supported.".into());
                }
                let raw = temporary.root.join("raw.wav");
                let clean = temporary.root.join("clean.wav");
                kelios_encode::decode_creator_audio(&path, &raw, &cancel)
                    .map_err(|_| "Audio decoding failed or was canceled.")?;
                kelios_audio::process_recorded_microphone_controlled(
                    &raw, &clean, None, mode, backend, &cancel, &progress,
                )
                .map_err(|_| {
                    "Voice enhancement failed or was canceled. Original audio was kept.".into()
                })
            }))
            .unwrap_or_else(|_| {
                Err(String::from("Voice enhancement stopped unexpectedly. Original audio was kept."))
            });
        if let Err(err) = &result {
            record_release_error(err.as_str());
        }
        *outcome.lock().unwrap() = Some(result);
        if cancel.load(Ordering::Acquire) {
            let mut slot = voice_job_slot().lock().unwrap();
            if slot.as_ref().is_some_and(|j| j.id == worker_id) {
                slot.take();
            }
        }
    });
    OpResult::ok(id)
}
#[tauri::command]
fn get_editor_voice_status(
    request_id: String,
    window: tauri::WebviewWindow,
) -> OpResult<VoiceStatus> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    let slot = voice_job_slot().lock().unwrap();
    let Some(j) = slot.as_ref().filter(|j| j.id == request_id) else {
        return OpResult::err("Voice job is unavailable.");
    };
    let result = j.outcome.lock().unwrap();
    let (state, error) = match result.as_ref() {
        None => ("processing", None),
        Some(Ok(())) => ("ready", None),
        Some(Err(e)) => ("failed", Some(e.clone())),
    };
    OpResult::ok(VoiceStatus {
        state: state.into(),
        progress: j.progress.load(Ordering::Acquire),
        error,
    })
}
#[tauri::command]
async fn get_editor_voice_preview(
    request_id: String,
    processed: bool,
    window: tauri::WebviewWindow,
) -> OpResult<String> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    let (temporary, start, duration, cancel) = {
        let slot = voice_job_slot().lock().unwrap();
        let Some(j) = slot.as_ref().filter(|j| j.id == request_id) else {
            return OpResult::err("Voice job is unavailable.");
        };
        if j.cancel.load(Ordering::Acquire)
            || !matches!(j.outcome.lock().unwrap().as_ref(), Some(Ok(())))
        {
            return OpResult::err("Voice enhancement is not ready.");
        }
        (
            j.temporary.clone(),
            j.preview_start,
            j.preview_duration,
            j.cancel.clone(),
        )
    };
    tauri::async_runtime::spawn_blocking(move || {
        use base64::Engine;
        let file = temporary
            .root
            .join(if processed { "clean.wav" } else { "raw.wav" });
        match kelios_encode::extract_analysis_audio_wav(&file, start, duration, &cancel) {
            Ok(wav) => OpResult::ok(base64::engine::general_purpose::STANDARD.encode(wav)),
            Err(_) => OpResult::err("Could not prepare the audio comparison."),
        }
    })
    .await
    .unwrap_or_else(|_| OpResult::err("Audio comparison failed."))
}
#[tauri::command]
fn cancel_editor_voice(request_id: String, window: tauri::WebviewWindow) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    let mut slot = voice_job_slot().lock().unwrap();
    if let Some(j) = slot.as_ref().filter(|j| j.id == request_id) {
        j.cancel.store(true, Ordering::Release);
        if j.outcome.lock().unwrap().is_some() {
            slot.take();
        }
    }
    OpResult::ok(())
}
#[tauri::command]
async fn apply_editor_voice(
    request_id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<EditorEditResult> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    tauri::async_runtime::spawn_blocking(move || {
        let mut slot = voice_job_slot().lock().unwrap();
        let Some(job) = slot.as_ref().filter(|j| j.id == request_id) else {
            return OpResult::err("Voice job is unavailable.");
        };
        if job.cancel.load(Ordering::Acquire)
            || !matches!(job.outcome.lock().unwrap().as_ref(), Some(Ok(())))
        {
            return OpResult::err("Voice enhancement is not ready.");
        }
        let state = app.state::<AppState>();
        let _coordinator = state.20.lock().unwrap();
        let Some(current) = state.10.lock().unwrap().clone() else {
            return OpResult::err("Open the original project first.");
        };
        if let Err(e) = job.revision.require_current(&current.edit_revision) {
            return OpResult::err(e);
        }
        if current.output_path != job.output_path {
            return OpResult::err("The project changed.");
        }
        let revision = match current.edit_revision.next() {
            Ok(r) => r,
            Err(e) => return OpResult::err(e),
        };
        let root = PathBuf::from(&current.output_path);
        let relative = format!("derived-audio/{}.wav", uuid::Uuid::new_v4());
        let destination = match editor_scoped_path(&root, &relative, true) {
            Ok(p) => p,
            Err(e) => return OpResult::err(e),
        };
        if std::fs::copy(job.temporary.root.join("clean.wav"), &destination).is_err() {
            let _ = std::fs::remove_file(&destination);
            return OpResult::err("Could not save the processed audio.");
        }
        if OpenOptions::new()
            .read(true)
            .write(true)
            .open(&destination)
            .and_then(|f| f.sync_all())
            .is_err()
        {
            let _ = std::fs::remove_file(&destination);
            return OpResult::err("Could not flush the processed audio.");
        }
        let mut candidate = current.project.clone();
        let Some(mut asset) = candidate.assets.iter().find(|a| a.id == job.asset).cloned() else {
            let _ = std::fs::remove_file(&destination);
            return OpResult::err("Audio source is unavailable.");
        };
        let id = format!("enhanced-{}", uuid::Uuid::new_v4());
        asset.id = id.clone();
        asset.relative_path = relative;
        asset.display_name = Some("Enhanced voice".into());
        asset.generated = true;
        let original=current.project.original_audio_assets.get(&job.asset).cloned().unwrap_or_else(||job.asset.clone());
        candidate.original_audio_assets.insert(id.clone(),original);
        asset.waveform = kelios_encode::summarize_media_audio(&destination).unwrap_or(None);
        candidate.assets.push(asset);
        for track in candidate.tracks.iter_mut().filter(|t| t.id == job.track) {
            for clip in &mut track.clips {
                if clip.asset_id == job.asset {
                    clip.asset_id = id.clone();
                }
            }
        }
        let mut history = state.12.lock().unwrap();
        history.ensure_project(&current.output_path);
        // Persistence can fail after publication; retain the derived file so
        // transaction recovery never references deleted processed audio.
        if let Err(e) = persist_editor_candidate(
            &current.project,
            &candidate,
            &mut history,
            "Enhanced voice".into(),
            |p| persist_editor_project(&app, &root, p),
        ) {
            return OpResult::err(e);
        }
        *state.10.lock().unwrap() = Some(make_revised_editor_session(
            &app,
            root,
            candidate.clone(),
            revision,
        ));
        slot.take();
        OpResult::ok(EditorEditResult {
            project: candidate,
            can_undo: true,
            can_redo: false,
        })
    })
    .await
    .unwrap_or_else(|_| {
        OpResult::err("Could not apply voice enhancement. Original audio was kept.")
    })
}
