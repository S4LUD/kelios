use super::*;

pub(super) fn apply_narration(
    request_id: String,
    app: tauri::AppHandle,
) -> OpResult<EditorEditResult> {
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
                "Voice previews cannot be added to the timeline. Choose Create voiceover.".into(),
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
            let mut input =
                std::fs::File::open(&source).map_err(|_| "The created voice is unavailable.")?;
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
            if let Some(segment) = job.caption_segment.as_ref() {
                candidate.install_caption_segment_voice(transcript, segment,
                    format!("caption-voice-{}", job.id), &asset_ids)?;
            } else {
                candidate.install_caption_voice(
                    transcript,
                    format!("caption-voice-{}", job.id),
                    &asset_ids,
                )?;
            }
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
