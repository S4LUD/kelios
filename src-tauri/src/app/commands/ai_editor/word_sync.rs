use super::*;

fn sync_track(project:&ProjectManifest,clip:Option<&str>)->Result<String,String> {
    let eligible=|track:&&kelios_project::ProjectTrack|!track.muted&&track.clips.iter().any(|clip|!clip.audio.muted)
        && matches!(track.kind,TrackKind::Audio|TrackKind::Microphone|TrackKind::SystemAudio|TrackKind::GeneratedVoice|TrackKind::SoundEffects);
    let tracks=project.tracks.iter().filter(eligible).collect::<Vec<_>>();
    if let Some(clip)=clip {
        return tracks.iter().find(|t|t.clips.iter().any(|c|c.id==clip&&!c.audio.muted))
            .map(|t|t.id.clone()).ok_or_else(||"Choose a matching, unmuted spoken-audio clip for word sync.".into());
    }
    if let Some(source)=project.transcripts.first().and_then(|t|t.source_track_id.as_deref()) {
        if tracks.iter().any(|t|t.id==source){return Ok(source.into());}
        return Err("The captions' source audio is unavailable or muted. Choose the matching audio explicitly.".into());
    }
    if tracks.len()==1 {return Ok(tracks[0].id.clone());}
    Err("Choose which spoken-audio track matches these captions before syncing words.".into())
}

// Cancelling the chat must also cancel its own recognition job, without
// cancelling an unrelated job the user started from the caption dialog.
struct OwnedCaptionJob(String);
impl Drop for OwnedCaptionJob {
    fn drop(&mut self) {
        if let Some(job)=caption_job_slot().lock().unwrap().as_ref().filter(|job|job.id==self.0) {
            job.cancel.store(true,Ordering::Release);
        }
    }
}

pub(super) async fn run(
    engine:Arc<Mutex<editor_ai_sandbox::AiPlanEngine>>,call:ai_connection::planner::ToolCall,
    app:tauri::AppHandle,window:tauri::WebviewWindow,id:String,revision:EditorRevision,
    generation:u64,cancel:Arc<AtomicBool>,auto_epoch:Option<u64>,
)->Result<serde_json::Value,ai_connection::AiError> {
    let result=run_inner(engine,call,&app,&window,&id,&revision,generation,&cancel,auto_epoch).await;
    if cancel.load(Ordering::Acquire){return Err(ai_connection::AiError::Canceled);}
    Ok(result.unwrap_or_else(|reason|serde_json::json!({"tool_error":reason,"executed":false,"saved_project_changed":false,"do_not_guess_phrase_timing":true})))
}

pub(super) async fn align(
    engine:Arc<Mutex<editor_ai_sandbox::AiPlanEngine>>,call:ai_connection::planner::ToolCall,
    app:tauri::AppHandle,window:tauri::WebviewWindow,id:String,revision:EditorRevision,
    generation:u64,cancel:Arc<AtomicBool>,auto_epoch:Option<u64>,
)->Result<serde_json::Value,ai_connection::AiError> {
    let args=match kelios_ai_contract::validate_call(&call.name,call.arguments.clone()) {
        Ok(kelios_ai_contract::ValidatedCall::AlignCaptionMedia(args))=>args,
        _=>return Err(ai_connection::AiError::ToolArguments)
    };
    let prerequisite={
        let engine=engine.lock().unwrap();let p=&engine.candidate;
        let transcript=p.transcripts.iter().find(|t|t.id==args.transcript.0);
        let segment=transcript.and_then(|t|t.segments.iter().find(|s|s.id==args.segment.0));
        let targets_exist=p.tracks.iter().any(|t|t.id==args.track.0&&matches!(t.kind,TrackKind::Screen|TrackKind::Media)&&args.items.iter().all(|item|
            t.clips.iter().any(|c|c.id==item.clip.0&&p.assets.iter().any(|a|a.id==c.asset_id&&a.kind==AssetKind::Image&&!a.is_element))));
        if !targets_exist||segment.is_none(){return Ok(serde_json::json!({"tool_error":"Read current caption and timeline image IDs before aligning.","executed":false}));}
        if p.caption_sync_state(segment.unwrap())==kelios_project::CaptionSyncState::Aligned {None}else {
            if p.transcripts.first().map(|t|t.id.as_str())!=Some(args.transcript.0.as_str()) {
                return Ok(serde_json::json!({"tool_error":"Automatic word sync currently uses the primary caption transcript. Choose it or sync the requested transcript first.","executed":false}));
            }
            let clip=transcript.and_then(|t|t.source_track_id.as_ref()).and_then(|id|p.tracks.iter().find(|t|&t.id==id))
                .and_then(|t|t.clips.iter().find(|c|!c.audio.muted)).map(|c|c.id.clone());
            Some(ai_connection::planner::ToolCall {name:"open_editor_workflow".into(),arguments:serde_json::json!({"action":"sync_caption_words","clip":clip})})
        }
    };
    if let Some(sync)=prerequisite {
        let result=run(engine.clone(),sync,app.clone(),window.clone(),id.clone(),revision.clone(),generation,cancel.clone(),auto_epoch).await?;
        if result["word_sync_ready"]!=true{return Ok(result);}
    }
    {
        let state:State<AppState>=app.state();let _mutation=state.20.lock().unwrap();
        ai_editor_guard(&state,&revision,generation,&cancel).map_err(|_|ai_connection::AiError::Canceled)?;
    }
    let result=engine.lock().unwrap().dispatch(call,&cancel);
    Ok(result.unwrap_or_else(|reason|serde_json::json!({"tool_error":reason,"executed":false,"saved_project_changed":false})))
}

async fn run_inner(
    engine:Arc<Mutex<editor_ai_sandbox::AiPlanEngine>>,call:ai_connection::planner::ToolCall,
    app:&tauri::AppHandle,window:&tauri::WebviewWindow,id:&str,revision:&EditorRevision,
    generation:u64,cancel:&Arc<AtomicBool>,auto_epoch:Option<u64>,
)->Result<serde_json::Value,String> {
    let kelios_ai_contract::ValidatedCall::OpenWorkflow(args)=kelios_ai_contract::validate_call(&call.name,call.arguments.clone())? else{return Err("Invalid word-sync action.".into());};
    if args.action!="sync_caption_words" {return Err("Invalid word-sync action.".into());}
    let key=serde_json::to_string(&args).map_err(|_|"Invalid word-sync request")?;
    let (track,creator,cached)={
        let engine=engine.lock().unwrap();
        kelios_ai_contract::validate_workflow(&engine.candidate,&args)?;
        let track=sync_track(&engine.candidate,args.clip.as_ref().map(|v|v.0.as_str()))?;
        // The existing recognizer owns the saved revision's source clock.
        // Never recognize against a different, already-retimed audio candidate.
        if engine.candidate.transcripts!=engine.base.transcripts
            || engine.candidate.tracks.iter().find(|t|t.id==track)!=engine.base.tracks.iter().find(|t|t.id==track) {
            return Err("Audio or captions have pending changes. Apply those changes before syncing words.".into());
        }
        let creator=engine.creator.clone();
        let cached=creator.lock().unwrap().caption_syncs.contains_key(&key);
        (track,creator,cached)
    };
    let effect_key=format!("word_sync:{track}");
    if creator.lock().unwrap().effects.get(&effect_key).is_some_and(|v|v["permission_denied"]==true) {
        return Err("Word sync was declined. Do not retry or guess phrase timings.".into());
    }
    if !cached {
        let allowed=editor_ai_visual_approval::authorize(app,window,id,revision,generation,cancel,&serde_json::Value::Null,auto_epoch,false,
            Some("Sync caption words to the matching audio on this device so I can align your media precisely?".into())).await.map_err(|e|e.request_message().to_owned())?;
        if !allowed {
            creator.lock().unwrap().effects.insert(effect_key,serde_json::json!({"permission_denied":true}));
            return Err("Word sync was declined. Do not retry or guess phrase timings.".into());
        }
        {
            let state:State<AppState>=app.state();let _mutation=state.20.lock().unwrap();
            ai_editor_guard(&state,revision,generation,cancel)?;
        }
        let started=begin_editor_captions(track.clone(),Some(true),revision.clone(),app.clone(),window.clone()).await;
        let job_id=started.data.ok_or_else(||started.error.unwrap_or_else(||"Could not start word sync.".into()))?;
        let owned=OwnedCaptionJob(job_id.clone());
        let measured=loop {
            {
                let state:State<AppState>=app.state();let _mutation=state.20.lock().unwrap();
                ai_editor_guard(&state,revision,generation,cancel)?;
            }
            let completed={
                let slot=caption_job_slot().lock().unwrap();
                let job=slot.as_ref().filter(|job|job.id==job_id).ok_or("Word-sync job was replaced.")?;
                if job.cancel.load(Ordering::Acquire){return Err("Word sync was canceled.".into());}
                let result=job.outcome.lock().unwrap().clone();
                result
            };
            if let Some(result)=completed {
                let transcript=result?;
                break transcript.segments.into_iter().flat_map(|s|s.words).collect::<Vec<_>>();
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        };
        creator.lock().unwrap().caption_syncs.insert(key,(track,measured));
        {
            let mut slot=caption_job_slot().lock().unwrap();
            if slot.as_ref().is_some_and(|job|job.id==job_id){slot.take();}
        }
        drop(owned);
    }
    let result=engine.lock().unwrap().dispatch(call,cancel)?;
    Ok(serde_json::json!({"word_sync_ready":true,"validated_in_sandbox":true,"saved_project_changed":false,
        "next_tool":"get_caption_segments","instruction":"Read measured phrase_timing.words, align the requested media, then finish the edit proposal.","result":result}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn word_sync_resolves_audio_without_guessing_between_tracks() {
        let mut project=ProjectManifest::new("sync-target",5.0,30);
        project.add_recording_track(TrackKind::Microphone,"mic.wav");
        let mic=project.tracks[0].id.clone();
        let clip=project.tracks[0].clips[0].id.clone();
        assert_eq!(sync_track(&project,None).unwrap(),mic);
        project.add_recording_track(TrackKind::SystemAudio,"system.wav");
        assert!(sync_track(&project,None).is_err());
        assert_eq!(sync_track(&project,Some(&clip)).unwrap(),mic);
        project.tracks[0].muted=true;
        assert!(sync_track(&project,Some(&clip)).is_err());
        project.apply_edit(EditOperation::AddCaption{start_ticks:0,end_ticks:1_000_000,text:"Hello".into()}).unwrap();
        project.transcripts[0].source_track_id=Some(mic);
        assert!(sync_track(&project,None).is_err(),"Do not substitute another track for an unavailable caption source");
    }

    #[test]
    fn word_sync_proposals_require_native_evidence_and_keep_measured_times() {
        let mut project=ProjectManifest::new("sync-proposal",5.0,30);
        project.add_recording_track(TrackKind::Microphone,"mic.wav");
        project.apply_edit(EditOperation::AddCaption{start_ticks:0,end_ticks:4_000_000,text:"Hello, world!".into()}).unwrap();
        project.add_recording_track(TrackKind::Screen,"image.png");
        let image_track=project.tracks.iter().find(|t|t.kind==TrackKind::Screen).unwrap().clone();
        project.assets.iter_mut().find(|a|a.id==image_track.clips[0].asset_id).unwrap().kind=kelios_project::AssetKind::Image;
        let track=project.tracks[0].id.clone();
        let args:kelios_ai_contract::EditorWorkflow=serde_json::from_value(serde_json::json!({"action":"sync_caption_words","clip":project.tracks[0].clips[0].id})).unwrap();
        let arguments=serde_json::to_value(&args).unwrap();
        let calls=||vec![EditorAiToolCall{name:"open_editor_workflow".into(),arguments:arguments.clone()}];
        let permission=kelios_ai_contract::ReadPermission{project_transcripts:true,..Default::default()};
        assert!(editor_ai_steps(calls(),&project,&permission).is_err(),"Model-authored timing cannot construct a sync step");
        assert!(serde_json::from_value::<EditorBatchStep>(serde_json::json!({"kind":"caption_word_sync","track":track,"words":[]})).is_err(),"External batch payloads cannot inject native recognition evidence");
        let mut context=editor_ai_creator::CreatorContext::default();
        context.caption_syncs.insert(serde_json::to_string(&args).unwrap(),(track.clone(),vec![
            kelios_project::TranscriptWord{id:"one".into(),text:"hello".into(),start_ticks:500_000,end_ticks:1_000_000},
            kelios_project::TranscriptWord{id:"two".into(),text:"world".into(),start_ticks:2_000_000,end_ticks:2_500_000},
        ]));
        let steps=editor_ai_steps_with_context(calls(),&project,&permission,&context).unwrap();
        let (candidate,_)=compile_editor_steps(&project,&steps,"sync-test","",|_|Err("No render expected".into()),&AtomicBool::new(false)).unwrap();
        assert_eq!(candidate.transcripts,project.transcripts,"Sync preserves caption text and display bounds");
        assert_eq!(candidate.tracks,project.tracks,"Sync does not move media or audio");
        let segment=&candidate.transcripts[0].segments[0];
        assert_eq!(candidate.caption_sync_state(segment),kelios_project::CaptionSyncState::Aligned);
        assert_eq!(candidate.caption_word_intervals(segment)[1].2,2_000_000);
        assert!(project.caption_word_sync.is_empty(),"Saved project stays unchanged until normal Apply");
        let mut aligned_calls=calls();
        aligned_calls.push(EditorAiToolCall{name:"align_media_to_caption".into(),arguments:serde_json::json!({"track":image_track.id,"transcript":project.transcripts[0].id,"segment":project.transcripts[0].segments[0].id,"items":[{"clip":image_track.clips[0].id,"phrase":"Hello world"}]})});
        let steps=editor_ai_steps_with_context(aligned_calls,&project,&permission,&context).unwrap();
        let (aligned,_)=compile_editor_steps(&project,&steps,"sync-and-align","",|_|Err("No render expected".into()),&AtomicBool::new(false)).unwrap();
        assert_eq!(aligned.tracks.iter().find(|t|t.kind==TrackKind::Screen).unwrap().clips[0].duration_ticks,4_000_000);
        assert_eq!(aligned.tracks[0],project.tracks[0],"Alignment keeps source audio unchanged");
        assert_eq!(aligned.transcripts,project.transcripts);
        assert_eq!(aligned.caption_sync_state(&aligned.transcripts[0].segments[0]),kelios_project::CaptionSyncState::Aligned);
    }
}
