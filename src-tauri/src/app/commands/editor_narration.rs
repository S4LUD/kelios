#[derive(Clone)]
struct PreparedVoice {
    filename: String,
    start: u64,
    duration: u64,
    waveform: Option<kelios_project::AudioWaveform>,
}
struct VoicePart {
    text: String,
    start: u64,
    end: Option<u64>,
    limit:Option<u64>,
}
#[derive(Clone)]
struct NarrationJob {
    id: String,
    revision: EditorRevision,
    output_path: String,
    caption_track: Option<String>,
    preview: bool,
    completed: Arc<AtomicU64>,
    total: u64,
    cancel: Arc<AtomicBool>,
    temporary: Arc<tempfile::TempDir>,
    outcome: Arc<Mutex<Option<Result<Vec<PreparedVoice>, String>>>>,
}
fn narration_job_slot() -> &'static Mutex<Option<NarrationJob>> {
    static JOB: std::sync::OnceLock<Mutex<Option<NarrationJob>>> = std::sync::OnceLock::new();
    JOB.get_or_init(|| Mutex::new(None))
}
#[derive(Serialize)]
struct NarrationStatus {
    completed: u64,
    total: u64,
    state: String,
    error: Option<String>,
}
#[tauri::command]
async fn begin_editor_narration(
    text: String,
    start_ticks: u64,
    caption_track_id: Option<String>,
    expected_revision: EditorRevision,
    voice: Option<kelios_project::NarrationOptions>,
    preview: Option<bool>,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<String> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    if let Err(e) = native_feature_access(&app)
        .await
        .require(licensing::policy::Feature::CreatorTools)
    {
        return OpResult::err(e);
    }
    let voice = voice.unwrap_or_default();
    if let Err(error) = voice.validate() {
        return OpResult::err(error);
    }
    let preview = preview.unwrap_or(false);
    let caption_track_id = if preview { None } else { caption_track_id };
    let text = if preview {
        "Hello! I'm your narrator. This is how your voiceover will sound.".to_owned()
    } else {
        text
    };
    let start_ticks = if preview { 0 } else { start_ticks };
    if caption_track_id.is_none() && (text.trim().is_empty() || text.chars().count() > 4000) {
        return OpResult::err("Enter some text, up to 4,000 characters.");
    }
    let state = app.state::<AppState>();
    let current = {
        let _guard = state.20.lock().unwrap();
        state.10.lock().unwrap().clone()
    };
    let Some(current) = current else {
        return OpResult::err("Open a project first.");
    };
    if let Err(e) = expected_revision.require_current(&current.edit_revision) {
        return OpResult::err(e);
    }
    if start_ticks > current.project.duration_ticks {
        return OpResult::err("Choose a position within the video.");
    }
    let parts = if let Some(id) = caption_track_id.as_ref() {
        let Some(transcript) = current.project.transcripts.iter().find(|t| &t.id == id) else {
            return OpResult::err("Generate captions first.");
        };
        if transcript.segments.is_empty() || transcript.segments.len() > 5000 {
            return OpResult::err("Choose a shorter set of captions.");
        }
        let mut parts = Vec::new();
        let mut letters = 0usize;
        let mut duration = 0u64;
        for (index,segment) in transcript.segments.iter().enumerate() {
            let text = segment.text();
            let count = text.chars().count();
            letters = letters.saturating_add(count);
            duration = duration.saturating_add(segment.end_ticks - segment.start_ticks);
            if count == 0
                || count > 4000
                || letters > 400000
                || duration / u64::from(current.project.timebase.ticks_per_second) > 14400
            {
                return OpResult::err(
                    "These captions are too long. Create the voice in smaller sections.",
                );
            }
            parts.push(VoicePart {
                text,
                start: segment.start_ticks,
                end: Some(segment.end_ticks),
                limit:match current.project.caption_voice_span_limit(id,index) {Ok(limit)=>Some(limit),Err(error)=>return OpResult::err(error)},
            });
        }
        parts
    } else {
        vec![VoicePart {
            text,
            start: start_ticks,
            end: None,
            limit:None,
        }]
    };
    let root = match app.path().resource_dir() {
        Ok(root) => root.join("resources/voice"),
        Err(_) => return OpResult::err("Voice creation is unavailable."),
    };
    #[cfg(debug_assertions)]
    let root = if root.join("bundle.json").is_file() {
        root
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/voice")
    };
    let temporary = match tempfile::Builder::new()
        .prefix("kelios-narration-")
        .tempdir()
    {
        Ok(t) => Arc::new(t),
        Err(_) => return OpResult::err("Could not prepare voice creation."),
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let outcome = Arc::new(Mutex::new(None));
    let completed = Arc::new(AtomicU64::new(0));
    let id = uuid::Uuid::new_v4().to_string();
    let mut slot = narration_job_slot().lock().unwrap();
    if slot
        .as_ref()
        .is_some_and(|j| j.outcome.lock().unwrap().is_none())
    {
        return OpResult::err("Voice creation is already running.");
    }
    *slot = Some(NarrationJob {
        id: id.clone(),
        revision: expected_revision,
        output_path: current.output_path,
        caption_track: caption_track_id,
        preview,
        completed: completed.clone(),
        total: parts.len() as u64,
        cancel: cancel.clone(),
        temporary: temporary.clone(),
        outcome: outcome.clone(),
    });
    drop(slot);
    tauri::async_runtime::spawn_blocking(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let synth = local_speech::VoiceSynth::open_cancellable(root, &cancel)?;
            let mut voices = Vec::new();
            for (index, part) in parts.into_iter().enumerate() {
                if cancel.load(Ordering::Acquire) {
                    return Err("Voice creation canceled.".into());
                }
                let filename = format!("voice-{index}.wav");
                let output = temporary.path().join(&filename);
                let natural = temporary.path().join(format!("natural-{index}.wav"));
                synth
                    .generate_with_options(
                        &part.text,
                        if part.end.is_some() {
                            &natural
                        } else {
                            &output
                        },
                        &cancel,
                        &voice,
                    )
                    .map_err(|e| {
                        if part.end.is_some() {
                            format!("Caption {}: {e}", index + 1)
                        } else {
                            e
                        }
                    })?;
                let duration = if let Some(end) = part.end {
                    let ticks=f64::from(current.project.timebase.ticks_per_second);
                    let limit=part.limit.ok_or("Caption timing is unavailable.")?;
                    let duration=end-part.start;
                    if duration!=limit {return Err("Caption timing changed. Create the voice again.".into());}
                    kelios_encode::fit_caption_voice(
                        &natural,
                        &output,
                        duration as f64 / ticks,
                        &cancel,
                    )
                    .map_err(|e| format!("Caption {}: {e}", index + 1))?;
                    duration
                } else {
                    let probe = kelios_encode::probe_media(&output)
                        .map_err(|_| "Could not read the created voice.")?;
                    if !probe.has_audio
                        || !probe.duration_s.is_finite()
                        || !(0.01..=600.0).contains(&probe.duration_s)
                    {
                        return Err("Voice creation produced invalid audio.".into());
                    }
                    (probe.duration_s * f64::from(current.project.timebase.ticks_per_second))
                        .round() as u64
                };
                let waveform = kelios_encode::summarize_media_audio(&output).unwrap_or(None);
                voices.push(PreparedVoice {
                    filename,
                    start: part.start,
                    duration,
                    waveform,
                });
                completed.fetch_add(1, Ordering::Release);
            }
            Ok(voices)
        }))
        .unwrap_or_else(|_| Err("Voice creation stopped. Your project was not changed.".into()));
        *outcome.lock().unwrap() = Some(result);
    });
    OpResult::ok(id)
}
#[tauri::command]
fn get_editor_narration_status(
    request_id: String,
    window: tauri::WebviewWindow,
) -> OpResult<NarrationStatus> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    let slot = narration_job_slot().lock().unwrap();
    let Some(job) = slot.as_ref().filter(|j| j.id == request_id) else {
        return OpResult::err("Voice creation is unavailable.");
    };
    let outcome = job.outcome.lock().unwrap();
    let (state, error) = match outcome.as_ref() {
        None => ("running", None),
        Some(Ok(_)) => ("ready", None),
        Some(Err(e)) => ("failed", Some(e.clone())),
    };
    OpResult::ok(NarrationStatus {
        completed: job.completed.load(Ordering::Acquire),
        total: job.total,
        state: state.into(),
        error,
    })
}
#[tauri::command]
fn cancel_editor_narration(request_id: String, window: tauri::WebviewWindow) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    let slot = narration_job_slot().lock().unwrap();
    if let Some(job) = slot.as_ref().filter(|j| j.id == request_id) {
        job.cancel.store(true, Ordering::Release);
    }
    OpResult::ok(())
}

#[tauri::command]
async fn get_editor_narration_preview(
    request_id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<String> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    if let Err(error) = native_feature_access(&app)
        .await
        .require(licensing::policy::Feature::CreatorTools)
    {
        return OpResult::err(error);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let prepare = || -> Result<String, String> {
            let job = narration_job_slot()
                .lock()
                .unwrap()
                .as_ref()
                .filter(|job| job.id == request_id)
                .cloned()
                .ok_or("Voice preview is unavailable.")?;
            let state = app.state::<AppState>();
            let current = {
                let _guard = state.20.lock().unwrap();
                state.10.lock().unwrap().clone()
            }
            .ok_or("Open the original project first.")?;
            if job.output_path != current.output_path {
                return Err("The project changed. Preview the voice again.".into());
            }
            job.revision.require_current(&current.edit_revision)?;
            let bytes = narration_preview_bytes(&job)?;
            use base64::Engine;
            Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
        };
        match prepare() {
            Ok(encoded) => OpResult::ok(encoded),
            Err(error) => OpResult::err(error),
        }
    })
    .await
    .unwrap_or_else(|_| OpResult::err("Could not prepare the voice preview."))
}

fn narration_preview_bytes(job: &NarrationJob) -> Result<Vec<u8>, String> {
    if !job.preview || job.cancel.load(Ordering::Acquire) {
        return Err("Voice preview is unavailable.".into());
    }
    if !matches!(job.outcome.lock().unwrap().as_ref(),Some(Ok(parts)) if parts.len()==1 && parts[0].filename=="voice-0.wav")
    {
        return Err("Voice preview is not ready.".into());
    }
    use std::io::Read;
    let path = job.temporary.path().join("voice-0.wav");
    let file = std::fs::File::open(path).map_err(|_| "Could not read the voice preview.")?;
    let mut bytes = Vec::new();
    file.take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read the voice preview.")?;
    if bytes.len() > 4 * 1024 * 1024
        || bytes.len() < 44
        || !bytes.starts_with(b"RIFF")
        || &bytes[8..12] != b"WAVE"
        || job.cancel.load(Ordering::Acquire)
    {
        return Err("Voice preview is unavailable or too long.".into());
    }
    Ok(bytes)
}
#[tauri::command]
async fn apply_editor_narration(
    request_id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<EditorEditResult> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    tauri::async_runtime::spawn_blocking(move || {
        let apply = || -> Result<EditorEditResult, String> {
            let job = narration_job_slot()
                .lock()
                .unwrap()
                .as_ref()
                .filter(|j| j.id == request_id)
                .cloned()
                .ok_or("Voice creation is unavailable.")?;
            if job.preview {
                return Err(
                    "Voice previews cannot be added to the timeline. Choose Create voiceover."
                        .into(),
                );
            }
            if job.cancel.load(Ordering::Acquire) {
                return Err("Voice creation canceled.".into());
            }
            let voices = match job.outcome.lock().unwrap().as_ref() {
                Some(Ok(voices)) => voices.clone(),
                Some(Err(e)) => return Err(e.clone()),
                None => return Err("Voice is still being created.".into()),
            };
            let state = app.state::<AppState>();
            let _guard = state.20.lock().unwrap();
            let current = state
                .10
                .lock()
                .unwrap()
                .clone()
                .ok_or("Open the original project first.")?;
            if current.output_path != job.output_path {
                return Err("The project changed. Create the voice again.".into());
            }
            job.revision.require_current(&current.edit_revision)?;
            let revision = current.edit_revision.next()?;
            let output_path = PathBuf::from(&current.output_path);
            protect_active_recording_path(&output_path)?;
            let root = editor_asset_root(&output_path)
                .canonicalize()
                .map_err(|_| "Project media is unavailable.")?;
            let folder = editor_import_directory(&output_path);
            std::fs::create_dir_all(&folder).map_err(|_| "Could not save the voice.")?;
            let folder = folder
                .canonicalize()
                .map_err(|_| "Voice folder is unavailable.")?;
            if !folder.starts_with(&root) {
                return Err("Voice folder is outside this project.".into());
            }
            let mut candidate = current.project.clone();
            let mut asset_ids = Vec::new();
            let mut created = NarrationFiles {
                paths: Vec::new(),
                published: false,
            };
            for voice in voices {
                if job.cancel.load(Ordering::Acquire) {
                    return Err("Voice creation canceled.".into());
                }
                let source = job.temporary.path().join(&voice.filename);
                let id = uuid::Uuid::new_v4().to_string();
                let destination = folder.join(format!("voice-{id}.wav"));
                let relative = destination
                    .strip_prefix(&root)
                    .map_err(|_| "Invalid voice folder.")?
                    .to_string_lossy()
                    .replace('\\', "/");
                let destination = editor_scoped_path(&root, &relative, true)?;
                let mut input = std::fs::File::open(&source)
                    .map_err(|_| "The created voice is unavailable.")?;
                let mut file = OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(&destination)
                    .map_err(|_| "Could not save the voice.")?;
                created.paths.push(destination.clone());
                std::io::copy(&mut input, &mut file)
                    .and_then(|_| file.sync_all())
                    .map_err(|_| "Could not save the voice.")?;
                let asset_id = format!("voice-{id}");
                candidate.assets.push(ProjectAsset {
                    id: asset_id.clone(),
                    kind: AssetKind::Audio,
                    display_name: Some("Voiceover".into()),
                    is_element: false,
                    generated: true,
                    relative_path: relative,
                    duration_ticks: voice.duration,
                    waveform: voice.waveform,
                });
                if job.caption_track.is_none() {
                    candidate
                        .apply_edit(EditOperation::AddAssetToTimeline {
                            asset_id: asset_id.clone(),
                            timeline_start_ticks: voice.start,
                            as_element: false,
                        })
                        .map_err(|e| e.to_string())?;
                }
                asset_ids.push(asset_id);
            }
            if let Some(transcript) = job.caption_track.as_ref() {
                candidate.install_caption_voice(
                    transcript,
                    format!("caption-voice-{}", job.id),
                    &asset_ids,
                )?;
            }
            let mut history = state.12.lock().unwrap();
            if job.cancel.load(Ordering::Acquire) {
                return Err("Voice creation canceled.".into());
            }
            history.ensure_project(&current.output_path);
            // If publication fails, retain the source: transaction recovery may
            // already reference it. Never delete a published/undo-owned asset.
            created.published = true;
            persist_editor_candidate(
                &current.project,
                &candidate,
                &mut history,
                "Created voiceover".into(),
                |p| persist_editor_project(&app, &output_path, p),
            )?;
            *state.10.lock().unwrap() = Some(make_revised_editor_session(
                &app,
                output_path,
                candidate.clone(),
                revision,
            ));
            job.cancel.store(true, Ordering::Release);
            Ok(EditorEditResult {
                project: candidate,
                can_undo: true,
                can_redo: false,
            })
        };
        match apply() {
            Ok(result) => OpResult::ok(result),
            Err(e) => OpResult::err(e),
        }
    })
    .await
    .unwrap_or_else(|_| OpResult::err("Could not add the created voice."))
}

struct NarrationFiles {
    paths: Vec<PathBuf>,
    published: bool,
}
impl Drop for NarrationFiles {
    fn drop(&mut self) {
        if !self.published {
            for path in &self.paths {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

#[cfg(test)]
mod narration_preview_tests {
    use super::*;
    fn job(preview: bool) -> NarrationJob {
        let temporary = Arc::new(tempfile::tempdir().unwrap());
        let mut wave = vec![0u8; 44];
        wave[..4].copy_from_slice(b"RIFF");
        wave[8..12].copy_from_slice(b"WAVE");
        std::fs::write(temporary.path().join("voice-0.wav"), wave).unwrap();
        NarrationJob {
            id: "preview".into(),
            revision: EditorRevision::fresh(),
            output_path: "local-project".into(),
            caption_track: None,
            preview,
            completed: Arc::new(AtomicU64::new(1)),
            total: 1,
            cancel: Arc::new(AtomicBool::new(false)),
            temporary,
            outcome: Arc::new(Mutex::new(Some(Ok(vec![PreparedVoice {
                filename: "voice-0.wav".into(),
                start: 0,
                duration: 1,
                waveform: None,
            }])))),
        }
    }
    #[test]
    fn only_ready_uncanceled_preview_jobs_expose_audio() {
        let sample = job(true);
        assert_eq!(narration_preview_bytes(&sample).unwrap().len(), 44);
        assert!(narration_preview_bytes(&job(false)).is_err());
        sample.cancel.store(true, Ordering::Release);
        assert!(narration_preview_bytes(&sample).is_err());
        let sample = job(true);
        *sample.outcome.lock().unwrap() = None;
        assert!(narration_preview_bytes(&sample).is_err());
        *sample.outcome.lock().unwrap() = Some(Err("failed".into()));
        assert!(narration_preview_bytes(&sample).is_err());
    }
    #[test]
    fn preview_payloads_are_size_bounded_and_wav_only() {
        let sample = job(true);
        let path = sample.temporary.path().join("voice-0.wav");
        std::fs::write(&path, vec![0; 4 * 1024 * 1024 + 1]).unwrap();
        assert!(narration_preview_bytes(&sample).is_err());
        std::fs::write(&path, b"not audio").unwrap();
        assert!(narration_preview_bytes(&sample).is_err());
        sample
            .outcome
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()[0]
            .filename = "../../elsewhere.wav".into();
        assert!(narration_preview_bytes(&sample).is_err());
    }
}
