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
            return Err("Open the original project to add this voiceover. Your finished audio was kept.".into());
        }
        validate_narration_destination(&job,&current.project)?;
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
            if !voice.guides.is_empty() {candidate.narration_guides.insert(asset_id.clone(),voice.guides);}
            if job.caption_track.is_none() {
                candidate
                    .apply_edit(EditOperation::AddAssetToTimeline {
                        asset_id: asset_id.clone(),
                        timeline_start_ticks: voice.start,
                        as_element: false,
                    })
                    .map_err(|e| e.to_string())?;
                if job.recipe.as_ref().is_some_and(|recipe|recipe.create_captions) && candidate.narration_guides.contains_key(&asset_id) {
                    let clip=candidate.tracks.iter().flat_map(|track|&track.clips).find(|clip|clip.asset_id==asset_id)
                        .ok_or("Story audio clip is unavailable.")?.id.clone();
                    candidate.install_story_captions(&clip)?;
                }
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
        if let Some(owned)=narration_job_slot().lock().unwrap().as_mut().filter(|owned|owned.id==job.id){owned.reference=None;}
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

/// Rebase additive narration onto the latest project, without accepting changed
/// caption text/timing or changing the project's source clock.
fn validate_narration_destination(job:&NarrationJob,current:&ProjectManifest)->Result<(),String> {
    if current.timebase.ticks_per_second!=job.timebase {return Err("The project's timebase changed. Your finished voiceover was kept.".into());}
    if let Some(snapshot)=job.caption_snapshot.as_ref() {
        let mut now=current.transcripts.iter().find(|track|track.id==snapshot.id).cloned()
            .ok_or("The original captions were removed. Your finished voiceover was kept.")?;
        if let Some(id)=job.caption_segment.as_ref(){now.segments.retain(|segment|&segment.id==id);}
        if &now!=snapshot {return Err("The target captions changed. Restore their original text and timing, or create a new voiceover. Your finished audio was kept.".into());}
    }
    Ok(())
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
mod background_tests {
    use super::*;
    #[test]
    fn additive_audio_accepts_unrelated_edits_and_rejects_changed_target_captions() {
        let mut project=ProjectManifest::new("background",5.0,30);
        let mut job=super::super::narration_preview_tests::job(false);
        job.timebase=project.timebase.ticks_per_second;
        assert!(validate_narration_destination(&job,&project).is_ok());
        project.duration_ticks+=1_000_000;project.project_id="Edited during generation".into();
        assert!(validate_narration_destination(&job,&project).is_ok());
        let track=kelios_project::TranscriptTrack{id:"captions".into(),language:"en".into(),source_track_id:None,segments:vec![]};
        project.transcripts.push(track.clone());job.caption_snapshot=Some(track);
        assert!(validate_narration_destination(&job,&project).is_ok());
        project.transcripts[0].language="ja".into();
        assert!(validate_narration_destination(&job,&project).unwrap_err().contains("finished audio was kept"));
        project.transcripts.clear();assert!(validate_narration_destination(&job,&project).is_err());
        job.caption_snapshot=None;project.timebase.ticks_per_second+=1;
        assert!(validate_narration_destination(&job,&project).is_err());
    }
}
