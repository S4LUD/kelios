// Whole edited-track captions: explicit upload consent, bounded source chunks,
// cancellation, immutable revision ownership and review before publication.
struct CaptionJob {
    id: String,
    revision: EditorRevision,
    output_path: String,
    cancel: Arc<AtomicBool>,
    completed: Arc<AtomicU64>,
    total: u64,
    outcome: Arc<Mutex<Option<Result<TranscriptTrack, String>>>>,
}
fn caption_job_slot() -> &'static Mutex<Option<CaptionJob>> {
    static JOB: std::sync::OnceLock<Mutex<Option<CaptionJob>>> = std::sync::OnceLock::new();
    JOB.get_or_init(|| Mutex::new(None))
}
#[derive(Serialize)]
struct CaptionJobStatus {
    id: String,
    state: String,
    completed: u64,
    total: u64,
    error: Option<String>,
    words: usize,
    preview: Vec<TranscriptSegment>,
}
#[tauri::command]
async fn begin_editor_captions(
    track_id: String,
    model: String,
    approve_cloud_audio: bool,
    expected_revision: EditorRevision,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<String> {
    if !editor_proposal_caller_allowed(&window) || !approve_cloud_audio {
        return OpResult::err("Approve audio upload from the editor before generating captions.");
    }
    if let Err(e) = native_feature_access(&app)
        .await
        .require(licensing::policy::Feature::AiEditing)
    {
        return OpResult::err(e);
    }
    if ai_connection::provider::validate_model(&model).is_err() {
        return OpResult::err("Choose a valid transcription model.");
    }
    let state = app.state::<AppState>();
    let session = {
        let _coordinator = state.20.lock().unwrap();
        match state.10.lock().unwrap().clone() {
            Some(s) => s,
            None => return OpResult::err("Open a project first."),
        }
    };
    if let Err(e) = expected_revision.require_current(&session.edit_revision) {
        return OpResult::err(e);
    }
    let chunks = match kelios_project::caption_chunks(&session.project, &track_id) {
        Ok(c) => c,
        Err(e) => return OpResult::err(e),
    };
    let (config, credential_target, generation) = {
        let runtime = state.24.lock().unwrap();
        if runtime.config.protocol == ai_connection::profiles::Protocol::Anthropic
            || !runtime.has_key
        {
            return OpResult::err(
                "Configure an OpenAI-compatible transcription provider and your own key in AI settings.",
            );
        }
        (
            runtime.config.clone(),
            runtime.credential_target(),
            runtime.generation,
        )
    };
    let key = match ai_connection::credentials::read(&credential_target) {
        Ok(Some(k)) => k,
        _ => return OpResult::err("The transcription key is unavailable in secure storage."),
    };
    let id = uuid::Uuid::new_v4().to_string();
    let cancel = Arc::new(AtomicBool::new(false));
    let completed = Arc::new(AtomicU64::new(0));
    let outcome = Arc::new(Mutex::new(None));
    let mut slot = caption_job_slot().lock().unwrap();
    if slot
        .as_ref()
        .is_some_and(|j| j.outcome.lock().unwrap().is_none())
    {
        return OpResult::err("A caption job is still running. Cancel it before starting another.");
    }
    *slot = Some(CaptionJob {
        id: id.clone(),
        revision: expected_revision.clone(),
        output_path: session.output_path.clone(),
        cancel: cancel.clone(),
        completed: completed.clone(),
        total: chunks.len() as u64,
        outcome: outcome.clone(),
    });
    drop(slot);
    tauri::async_runtime::spawn_blocking(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || -> Result<TranscriptTrack, String> {
                let state = app.state::<AppState>();
                let output = Path::new(&session.output_path)
                    .canonicalize()
                    .map_err(|_| "Project is unavailable.")?;
                let root = if output.is_dir() {
                    output
                } else {
                    output
                        .parent()
                        .ok_or("Project folder is unavailable.")?
                        .to_path_buf()
                };
                let mut paths = std::collections::HashMap::new();
                let mut leases = Vec::new();
                for chunk in &chunks {
                    if paths.contains_key(&chunk.clip.asset_id) {
                        continue;
                    }
                    let asset = session
                        .project
                        .assets
                        .iter()
                        .find(|a| a.id == chunk.clip.asset_id)
                        .ok_or("Audio asset is missing.")?;
                    let path = editor_scoped_path(&root, &asset.relative_path, false)?;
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
                    let metadata = lease
                        .metadata()
                        .map_err(|_| "Audio source is unavailable.")?;
                    if editor_is_link(&metadata) || !metadata.is_file() {
                        return Err("Linked audio sources are not supported.".into());
                    }
                    paths.insert(chunk.clip.asset_id.clone(), path);
                    leases.push(lease);
                }
                let ticks = session.project.timebase.ticks_per_second;
                let mut words = Vec::new();
                for chunk in chunks {
                    if cancel.load(Ordering::Acquire) {
                        return Err(
                            "Caption generation canceled. Existing captions were kept.".into()
                        );
                    }
                    {
                        let active = state.10.lock().unwrap();
                        let current = active.as_ref().ok_or("The editor was closed.")?;
                        expected_revision.require_current(&current.edit_revision)?;
                    }
                    if state.24.lock().unwrap().generation != generation {
                        return Err("The transcription provider changed. Start again.".into());
                    }
                    let wav = kelios_encode::extract_analysis_audio_wav(
                        &paths[&chunk.clip.asset_id],
                        chunk.start as f64 / f64::from(ticks),
                        (chunk.end - chunk.start) as f64 / f64::from(ticks),
                        &cancel,
                    )
                    .map_err(|_| "Audio decoding failed or was canceled.")?;
                    let actual_end = chunk
                        .start
                        .saturating_add(
                            ((wav.len().saturating_sub(44)) / 2) as u64 * u64::from(ticks) / 16000,
                        )
                        .min(chunk.end);
                    let response =
                        tauri::async_runtime::block_on(ai_connection::transcription::transcribe(
                            &config,
                            &key,
                            &model,
                            wav,
                            chunk.start,
                            actual_end,
                            ticks,
                            &cancel,
                        ))
                        .map_err(|e| e.message().to_owned())?;
                    for word in response["words"]
                        .as_array()
                        .ok_or("The provider did not return word timestamps.")?
                    {
                        let a = word["source_start"]
                            .as_str()
                            .and_then(|v| v.parse().ok())
                            .ok_or("Invalid word timestamp.")?;
                        let b = word["source_end"]
                            .as_str()
                            .and_then(|v| v.parse().ok())
                            .ok_or("Invalid word timestamp.")?;
                        words.push(kelios_project::caption_word(
                            &chunk,
                            word["text"]
                                .as_str()
                                .ok_or("Invalid transcription text.")?
                                .into(),
                            a,
                            b,
                            words.len(),
                        )?);
                    }
                    completed.fetch_add(1, Ordering::Release);
                }
                if cancel.load(Ordering::Acquire) {
                    return Err("Caption generation canceled.".into());
                }
                kelios_project::generated_captions(track_id, words, ticks)
            },
        ))
        .unwrap_or_else(|_| {
            Err("Caption generation stopped unexpectedly. Existing captions were kept.".into())
        });
        *outcome.lock().unwrap() = Some(result);
    });
    OpResult::ok(id)
}
#[tauri::command]
fn get_editor_caption_status(
    request_id: String,
    window: tauri::WebviewWindow,
) -> OpResult<CaptionJobStatus> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    let slot = caption_job_slot().lock().unwrap();
    let Some(job) = slot.as_ref().filter(|j| j.id == request_id) else {
        return OpResult::err("Caption job is unavailable.");
    };
    let result = job.outcome.lock().unwrap();
    let (state, error, words) = match result.as_ref() {
        None => ("running", None, 0),
        Some(Ok(t)) => (
            "ready",
            None,
            t.segments.iter().map(|s| s.words.len()).sum(),
        ),
        Some(Err(e)) => ("failed", Some(e.clone()), 0),
    };
    let preview = match result.as_ref() {
        Some(Ok(t)) => t.segments.iter().take(10).cloned().collect(),
        _ => Vec::new(),
    };
    OpResult::ok(CaptionJobStatus {
        id: job.id.clone(),
        state: state.into(),
        completed: job.completed.load(Ordering::Acquire),
        total: job.total,
        error,
        words,
        preview,
    })
}
#[tauri::command]
fn cancel_editor_captions(request_id: String, window: tauri::WebviewWindow) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    let slot = caption_job_slot().lock().unwrap();
    if let Some(job) = slot.as_ref().filter(|j| j.id == request_id) {
        job.cancel.store(true, Ordering::Release);
    }
    OpResult::ok(())
}
#[tauri::command]
async fn apply_editor_captions(
    request_id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<EditorEditResult> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    tauri::async_runtime::spawn_blocking(move || {
        let slot = caption_job_slot().lock().unwrap();
        let Some(job) = slot.as_ref().filter(|j| j.id == request_id) else {
            return OpResult::err("Caption job is unavailable.");
        };
        if job.cancel.load(Ordering::Acquire) {
            return OpResult::err("Caption generation was canceled.");
        }
        let transcript = match job.outcome.lock().unwrap().as_ref() {
            Some(Ok(t)) => t.clone(),
            Some(Err(e)) => return OpResult::err(e),
            None => return OpResult::err("Captions are still generating."),
        };
        let state = app.state::<AppState>();
        let _coordinator = state.20.lock().unwrap();
        let Some(current) = state.10.lock().unwrap().clone() else {
            return OpResult::err("Open the original project first.");
        };
        if current.output_path != job.output_path {
            return OpResult::err("The project changed. Generate captions again.");
        }
        if let Err(e) = job.revision.require_current(&current.edit_revision) {
            return OpResult::err(e);
        }
        let revision = match current.edit_revision.next() {
            Ok(r) => r,
            Err(e) => return OpResult::err(e),
        };
        let mut candidate = current.project.clone();
        candidate.transcripts.clear();
        candidate.transcripts.push(transcript);
        candidate.captions_enabled = true;
        let mut history = state.12.lock().unwrap();
        history.ensure_project(&current.output_path);
        let path = std::path::PathBuf::from(&current.output_path);
        if let Err(e) = persist_editor_candidate(
            &current.project,
            &candidate,
            &mut history,
            "Generated captions".into(),
            |p| persist_editor_project(&app, &path, p),
        ) {
            return OpResult::err(e);
        }
        *state.10.lock().unwrap() = Some(make_revised_editor_session(
            &app,
            path,
            candidate.clone(),
            revision,
        ));
        job.cancel.store(true, Ordering::Release);
        OpResult::ok(EditorEditResult {
            project: candidate,
            can_undo: true,
            can_redo: false,
        })
    })
    .await
    .unwrap_or_else(|_| OpResult::err("Caption publication failed. Existing captions were kept."))
}
