// Whole edited-track captions: local English recognition, bounded source chunks,
// cancellation, immutable revision ownership and review before publication.
struct CaptionJob {
    sync_words:bool,
    track_id:String,
    caption_snapshot:Option<TranscriptTrack>,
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
    sync_words:bool,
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
    sync_words:Option<bool>,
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
    let state = app.state::<AppState>();
    let sync_words=sync_words.unwrap_or(false);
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
    if sync_words && session.project.transcripts.first().is_none_or(|t|t.segments.is_empty()) {
        return OpResult::err("Add captions before syncing words.");
    }
    if sync_words && session.project.transcripts.first().is_some_and(|track|
        !matches!(track.language.as_str(),"und"|"en"|"en-US"|"en-GB") || track.segments.iter().any(|segment|segment.text().chars().any(|ch|ch.is_alphabetic()&&!ch.is_ascii()))) {
        return OpResult::err("Word sync currently supports English audio and captions only.");
    }
    let chunks = match kelios_project::caption_chunks(&session.project, &track_id) {
        Ok(c) => c,
        Err(e) => return OpResult::err(e),
    };
    let speech_root = match local_speech::packs::root(&app,"captions") {
        Ok(root) => root,
        Err(_) => return OpResult::err("The application speech resources are unavailable."),
    };
    let id = uuid::Uuid::new_v4().to_string();
    let cancel = Arc::new(AtomicBool::new(false));
    let completed = Arc::new(AtomicU64::new(0));
    let outcome = Arc::new(Mutex::new(None));
    let mut slot = caption_job_slot().lock().unwrap();
    if slot.as_ref().is_some_and(|job|job.sync_words && !job.cancel.load(Ordering::Acquire)
        && job.outcome.lock().unwrap().as_ref().is_some_and(Result::is_ok)) {
        return OpResult::err("Apply or discard the existing caption word timing before starting another caption job.");
    }
    if slot
        .as_ref()
        .is_some_and(|j| j.outcome.lock().unwrap().is_none())
    {
        return OpResult::err("A caption job is still running. Cancel it before starting another.");
    }
    *slot = Some(CaptionJob {
        sync_words,track_id:track_id.clone(),caption_snapshot:sync_words.then(||session.project.transcripts[0].clone()),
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
                let recognizer = local_speech::Recognizer::open_cancellable(speech_root,&cancel)?;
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
                    let asset=session.project.original_audio_asset(&asset.id)?;
                    let mic=session.project.tracks.iter().any(|t|t.id==track_id && t.kind==TrackKind::Microphone);
                    let source_path=if mic && asset.relative_path=="microphone-clean.wav" {
                        // Older recordings predate explicit source provenance.
                        "microphone.wav"
                    } else {
                        if mic && asset.display_name.as_deref()==Some("Enhanced voice") {
                            return Err("The original microphone audio is unavailable for this older enhanced clip.".into());
                        }
                        &asset.relative_path
                    };
                    let path = editor_scoped_path(&root, source_path, false)?;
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
                let mut words:Vec<kelios_project::TranscriptWord> = Vec::new();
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

                    let mut context=chunk.clone();
                    context.start=chunk.start.saturating_sub(u64::from(ticks)*2).max(chunk.clip.source_start_ticks);
                    context.end=chunk.end.saturating_add(u64::from(ticks)*2)
                        .min(chunk.clip.source_start_ticks.saturating_add(chunk.clip.source_duration_ticks()));
                    let wav = kelios_encode::extract_analysis_audio_wav(
                        &paths[&chunk.clip.asset_id],
                        context.start as f64 / f64::from(ticks),
                        (context.end - context.start) as f64 / f64::from(ticks),
                        &cancel,
                    )
                    .map_err(|_| "Audio decoding failed or was canceled.")?;
                    let actual_end = context
                        .start
                        .saturating_add(
                            ((wav.len().saturating_sub(44)) / 2) as u64 * u64::from(ticks) / 16000,
                        )
                        .min(context.end);
                    context.end=actual_end;
                    for word in
                        recognizer.transcribe(&wav, context.start, actual_end, ticks, &cancel)?
                    {
                        // Context may recognize the adjacent window's words.
                        // Assign by midpoint so a boundary word is kept whole.
                        let midpoint=word.start+(word.end-word.start)/2;
                        if midpoint<chunk.start || midpoint>=chunk.end {continue;}
                        let placed=kelios_project::caption_word(
                            &context,
                            word.text,
                            word.start,
                            word.end,
                            words.len(),
                        )?;
                        // Neighboring context windows may disagree slightly
                        // on an offset. Keep the next measured onset and cap
                        // the preceding caption, never shift source audio.
                        if let Some(previous)=words.last_mut() {
                            if placed.start_ticks<=previous.start_ticks {return Err("Could not resolve caption timing. Existing captions were kept.".into());}
                            previous.end_ticks=previous.end_ticks.min(placed.start_ticks);
                        }
                        words.push(placed);
                    }
                    completed.fetch_add(1, Ordering::Release);
                }
                if cancel.load(Ordering::Acquire) {
                    return Err("Caption generation canceled.".into());
                }
                let mut transcript = kelios_project::generated_captions(track_id, words, ticks)?;
                transcript.language = "en".into();
                if sync_words {
                    let mut candidate=session.project.clone();
                    let measured=transcript.segments.iter().flat_map(|segment|segment.words.clone()).collect::<Vec<_>>();
                    candidate.sync_caption_words(transcript.source_track_id.as_deref().ok_or("Audio track is unavailable.")?,&measured)?;
                }
                Ok(transcript)
            },
        ))
        .unwrap_or_else(|_| {
            Err("Caption generation stopped unexpectedly. Existing captions were kept.".into())
        });
        if let Err(ref err) = result {
            record_release_error(err);
        }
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
            if job.sync_words {job.caption_snapshot.as_ref().map_or(0,|t|t.segments.iter().map(|s|s.text().split_whitespace().count()).sum())}else{t.segments.iter().map(|s| s.words.len()).sum()},
        ),
        Some(Err(e)) => ("failed", Some(e.clone()), 0),
    };
    let preview = match result.as_ref() {
        Some(Ok(t)) => job.caption_snapshot.as_ref().unwrap_or(t).segments.iter().take(10).cloned().collect(),
        _ => Vec::new(),
    };
    OpResult::ok(CaptionJobStatus {
        sync_words:job.sync_words,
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
    if let Err(e)=native_feature_access(&app).await.require(feature_policy::Feature::CreatorTools){return OpResult::err(e);}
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
        let measured=transcript.segments.iter().flat_map(|segment|segment.words.clone()).collect::<Vec<_>>();
        if job.sync_words {
            if let Err(e)=candidate.sync_caption_words(&job.track_id,&measured){return OpResult::err(e);}
        } else {
            candidate.transcripts.clear();
            candidate.transcripts.push(transcript);
            candidate.caption_word_sync.clear();
            // These are measured ASR words, not the estimated SRT/manual clock.
            let _=candidate.sync_caption_words(&job.track_id,&measured);
        }
        candidate.captions_enabled = true;
        let mut history = state.12.lock().unwrap();
        history.ensure_project(&current.output_path);
        let path = std::path::PathBuf::from(&current.output_path);
        if let Err(e) = persist_editor_candidate(
            &current.project,
            &candidate,
            &mut history,
            if job.sync_words {"Synced caption words"}else{"Generated captions"}.into(),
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
