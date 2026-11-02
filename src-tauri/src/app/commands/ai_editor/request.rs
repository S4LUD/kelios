use super::editor_ai_sandbox::AiPlanEngine;
use super::*;

pub(super) async fn run_ai_editor_request(
    request_id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<AiEditResult> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted Windows editor required");
    }
    let worker = app.clone();
    let id = request_id.clone();
    let initialized = tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = worker.state();
        let _mutation = state.20.lock().unwrap();
        let mut requests = state.25.lock().unwrap();
        let request = requests.get_mut(&id).ok_or("AI request unavailable")?;
        if request.started || request.created.elapsed().as_secs() >= 120 {
            return Err("AI request already started or expired".to_owned());
        }
        ai_editor_guard(
            &state,
            &request.revision,
            request.generation,
            &request.cancel,
        )?;
        request.started = true;
        let current = state.10.lock().unwrap().clone().ok_or("editor closed")?;
        let credential_target = state.24.lock().unwrap().credential_target();
        let key = ai_connection::credentials::read(&credential_target)
            .map_err(|_| "secure credential unavailable")?
            .ok_or("AI credential removed")?;
        if key.fingerprint() != request.credential_fingerprint {
            return Err("AI credential changed".into());
        }
        let permission = ai_request_permission(&current.project, &request.grant)?;
        let approved_words = current
            .project
            .transcripts
            .iter()
            .filter(|t| {
                permission.project_transcripts||permission
                    .transcript
                    .as_ref()
                    .is_some_and(|(id, _, _)| id == &t.id)
            })
            .flat_map(|t| &t.segments)
            .flat_map(|s| &s.words)
            .filter(|w| {
                permission.project_transcripts||permission
                    .transcript
                    .as_ref()
                    .is_some_and(|(_, start, end)| w.start_ticks >= *start && w.end_ticks <= *end)
            })
            .map(|w| w.id.clone())
            .collect();
        let model = state.24.lock().unwrap().model.clone();
        let policy = state.24.lock().unwrap().routing_policy;
        let config = state.24.lock().unwrap().config.clone();
        Ok::<_, String>((
            current,
            key,
            model,
            request.generation,
            permission,
            approved_words,
            request.instruction.clone(),
            request.conversation.clone(),
            request.selected_clip.clone(),
            request.playhead_ticks,
            request.visual_scope.clone(),
            request.creator.clone(),
            request.cancel.clone(),
            policy,
            config,
            request.mentioned_items.clone(),
        ))
    })
    .await;
    let (
        current,
        key,
        model,
        generation,
        permission,
        approved_words,
        instruction,
        conversation,
        selected,
        playhead_ticks,
        visual_scope,
        creator,
        cancel,
        policy,
        config,
        mentioned_items,
    ) = match initialized {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => {
            if e != "AI request already started or expired" {
                let _ = cancel_ai_editor_request(request_id, app, window).await;
            }
            return OpResult::err(e);
        }
        Err(_) => {
            let _ = cancel_ai_editor_request(request_id, app, window).await;
            return OpResult::err("Could not initialize AI request");
        }
    };
    let credential_anchor = key.fingerprint();
    let revision = current.edit_revision.clone();
    let monitor_app = app.clone();
    let monitor_revision = revision.clone();
    let monitor_cancel = cancel.clone();
    let watcher = tauri::async_runtime::spawn(async move {
        while !monitor_cancel.load(Ordering::Acquire) {
            let state: State<AppState> = monitor_app.state();
            if ai_editor_guard(&state, &monitor_revision, generation, &monitor_cancel).is_err() {
                monitor_cancel.store(true, Ordering::Release);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    });
    let init_app = app.clone();
    let init_id = request_id.clone();
    let init_cancel = cancel.clone();
    let engine_task = tauri::async_runtime::spawn_blocking(move || {
        let store = editor_transaction_store(&init_app, Path::new(&current.output_path))
            .map_err(|_| "Could not open the local project transaction store. Reopen the project and check folder access.")?;
        let (fingerprint, leases) = store.fingerprint(&current.project, &init_cancel, true)
            .map_err(|_| if init_cancel.load(Ordering::Acquire) {"AI request canceled; nothing was applied."} else {
                "Could not verify project media. Check that its files are available and accessible; nothing was applied."
            })?;
        let folder = editor_generated_assets_folder(&store, Path::new(&current.output_path))
            .map_err(|_| {
                "Could not resolve the project's generated-assets folder; nothing was applied."
            })?;
        creator.lock().unwrap().root=Some(init_app.path().app_config_dir().map_err(|_|"Style preset configuration is unavailable.")?.join("creator-presets"));
        let timeline_memory = editor_ai_timeline_memory::acquire(&current.project, &current.edit_revision, &init_cancel)?;
        Ok::<_, String>(AiPlanEngine {
            timeline_memory,
            creator,
            candidate: current.project.clone(),
            base: current.project,
            permission,
            approved_words,
            calls: vec![],
            workflows: vec![],
            visuals:editor_ai_visual::VisualReader::new(visual_scope,&[]),
            store,
            folder,
            id: init_id,
            fingerprint,
            _source_leases: leases,
            render_cache: Default::default(),
        })
    });
    let mut result=async {
        let mut engine=match tokio::time::timeout(std::time::Duration::from_secs(30),engine_task).await {
            Ok(Ok(Ok(v)))=>v,
            Ok(Ok(Err(e)))=>return Err(e),
            Ok(Err(_))=>return Err("Local context preparation worker failed; nothing was applied.".into()),
            Err(_)=>{cancel.store(true,Ordering::Release);return Err("Project media verification exceeded 30 seconds; nothing was applied.".into());}
        };
        let initial=kelios_ai_contract::read(&engine.base,kelios_ai_contract::validate_call("get_project",serde_json::json!({}))?,&engine.permission)?;
        let mut context=serde_json::json!({"project":initial,"selected_clip":selected,"playhead_ticks":playhead_ticks.to_string(),"omissions":"No filenames, paths, private notes or teleprompter. No media unless explicitly approved below. Additional metadata is paginated."});
        context["visual_access"]=serde_json::json!(true);
        context["mentioned_items"]=mentioned_items;
        context["visual_focus"]=engine.visuals.scope.as_ref().map(|s|s.summary()).unwrap_or(serde_json::Value::Null);
        let (images,auto_approval_generation) = {
            let state:State<AppState>=app.state();
            let jobs=state.25.lock().unwrap();
            let job=jobs.get(&request_id).ok_or("request canceled")?;
            if let Some(attachment)=&job.analysis {
                if attachment.cancel.load(Ordering::Acquire) {return Err("analysis consent revoked".into());}
                let (evidence,images)=analysis_planning_context(attachment,job.send_frames);
                context["approved_analysis"]=evidence;
                (images,job.auto_approval_generation)
            } else {(vec![],job.auto_approval_generation)}
        };
        context["edit_approval_mode"]=serde_json::json!(if auto_approval_generation.is_some(){"auto_apply"}else{"review_first"});
        let caption_authorized = require_ai_auto_approval(auto_approval_generation, &ai_edit_approval_state().lock().unwrap()).is_ok();
        context["timeline_inspection"] = engine.timeline_memory.lock().unwrap().context(&engine.permission, caption_authorized);
        engine.visuals.reserve_existing(&images);
        let analyzed=context.get("approved_analysis").is_some();
        let transcript=engine.permission.project_transcripts||engine.permission.transcript.is_some();let engine=Arc::new(Mutex::new(engine));
        {let state:State<AppState>=app.state();if let Some(job)=state.25.lock().unwrap().get_mut(&request_id) {job.phase="requesting";};}
        let dispatch_engine=engine.clone();let dispatch_window=window.clone();let dispatch_app=app.clone();let dispatch_id=request_id.clone();let dispatch_revision=revision.clone();let dispatch_cancel=cancel.clone();
        let text_app=app.clone();let text_window=window.clone();let text_id=request_id.clone();let text_cancel=cancel.clone();
        let text_sink:Arc<dyn Fn(&str)+Send+Sync>=Arc::new(move |text| {
            if text.len()>16384 || text_cancel.load(Ordering::Acquire) {return;}
            push_ai_stream_update(&text_app,&text_window,&text_id,Some(text),None,false);
        });
        let thought_app=app.clone();let thought_window=window.clone();let thought_id=request_id.clone();let thought_cancel=cancel.clone();
        let thinking_sink:Arc<dyn Fn(&str)+Send+Sync>=Arc::new(move |text| {
            if text.len()>16384 || thought_cancel.load(Ordering::Acquire) {return;}
            push_ai_stream_update(&thought_app,&thought_window,&thought_id,None,Some(text),false);
        });
        let tool_app=app.clone();let tool_window=window.clone();let tool_id=request_id.clone();
        let tool_sink:Arc<dyn Fn(Option<&str>)+Send+Sync>=Arc::new(move |name|push_ai_tool_activity(&tool_app,&tool_window,&tool_id,name));
        let round_app=app.clone();let round_window=window.clone();let round_id=request_id.clone();
        let round_sink:Arc<dyn Fn()+Send+Sync>=Arc::new(move||push_ai_round_start(&round_app,&round_window,&round_id));
        let output=match ai_connection::planner::plan(ai_connection::planner::PlanningInput {conversation,images,config,key,model:model.clone(),instruction,context,allow_transcript:transcript,cancel:cancel.clone(),routing_policy:policy},move |call| {
            let engine=dispatch_engine.clone();let app=dispatch_app.clone();let window=dispatch_window.clone();let id=dispatch_id.clone();let revision=dispatch_revision.clone();let cancel=dispatch_cancel.clone();
            async move {
                if call.name=="align_media_to_caption" {
                    return editor_ai_word_sync::align(engine,call,app,window,id,revision,generation,cancel,auto_approval_generation).await;
                }
                if call.name=="open_editor_workflow" && call.arguments["action"]=="sync_caption_words" {
                    return editor_ai_word_sync::run(engine,call,app,window,id,revision,generation,cancel,auto_approval_generation).await;
                }
                if matches!(call.name.as_str(),"save_style_preset"|"delete_style_preset") {
                    let (snapshot,creator,prompt,completed)={
                        let engine=engine.lock().unwrap();let creator=engine.creator.clone();
                        let mut data=creator.lock().unwrap();
                        let parsed=kelios_ai_contract::validate_call(&call.name,call.arguments.clone()).map_err(|_|ai_connection::AiError::ToolArguments)?;
                        let prompt=match parsed {
                            kelios_ai_contract::ValidatedCall::StyleSave(args)=>format!("Save the current proposed style as preset ‘{}’? This does not apply pending project edits.",args.name.trim()),
                            kelios_ai_contract::ValidatedCall::StyleDelete(args)=>{
                                if let Err(error)=data.load(&cancel){return Ok(serde_json::json!({"tool_error":error,"executed":false}));}
                                let Some(preset)=data.presets.get(&args.id.0) else{return Ok(serde_json::json!({"tool_error":"Style preset not found. Read get_style_presets first.","executed":false}));};
                                format!("Delete saved style preset ‘{}’? Existing projects are unchanged.",preset.name)
                            },
                            _=>return Err(ai_connection::AiError::ToolArguments)
                        };
                        let completed=data.effects.get(&format!("{}:{}",call.name,call.arguments)).cloned();
                        (engine.candidate.clone(),creator.clone(),prompt,completed)
                    };
                    if let Some(completed)=completed{return Ok(completed);}
                    if !editor_ai_visual_approval::authorize(&app,&window,&id,&revision,generation,&cancel,&serde_json::Value::Null,auto_approval_generation,false,Some(prompt)).await? {
                        let denied=serde_json::json!({"permission_error":"Preset action declined; do not retry this action.","executed":false});
                        creator.lock().unwrap().effects.insert(format!("{}:{}",call.name,call.arguments),denied.clone());
                        return Ok(denied);
                    }
                    return match tauri::async_runtime::spawn_blocking(move || {
                        let state:State<AppState>=app.state();let _mutation=state.20.lock().unwrap();
                        ai_editor_guard(&state,&revision,generation,&cancel).map_err(|_|ai_connection::AiError::Canceled)?;
                        let result=match creator.lock().unwrap().write(&call,&snapshot,&cancel) {
                            Ok(result)=>result,Err(error)=>serde_json::json!({"tool_error":error,"executed":false})
                        };
                        if result["preset_saved"]==true||result["preset_deleted"]==true {
                            if let Some(job)=state.25.lock().unwrap().get_mut(&id){job.preset_changes=true;}
                        }
                        Ok(result)
                    }).await {Ok(result)=>result,Err(_)=>Err(ai_connection::AiError::Malformed)};
                }
                let visual=call.name=="inspect_visuals";
                let captions=matches!(call.name.as_str(),"get_transcript"|"get_caption_segments"|"get_narration_guides"|"get_cleanup_candidates");
                let worker_app=app.clone();let worker_id=id.clone();let worker_revision=revision.clone();let worker_cancel=cancel.clone();let worker_engine=engine.clone();
                let (result,previous)=match tauri::async_runtime::spawn_blocking(move || {
                    let state:State<AppState>=worker_app.state();
                    {let _mutation=state.20.lock().unwrap();ai_editor_guard(&state,&worker_revision,generation,&worker_cancel).map_err(|_|ai_connection::AiError::Canceled)?;}
                    {let mut jobs=state.25.lock().unwrap();if let Some(job)=jobs.get_mut(&worker_id) {
                        if (visual&&job.visual_denied)||(captions&&job.captions_denied) {return Ok((serde_json::json!({"visual_error":"Permission was declined. Do not ask again in this message; continue without the requested context.","new_images":0}),None));}
                        job.phase="validating";job.calls+=1;
                    }}
                    let mut engine=worker_engine.lock().unwrap();
                    let previous=visual.then(||engine.visuals.clone());
                    let result=engine.dispatch(call,&worker_cancel).map_err(|_|ai_connection::AiError::Malformed)?;
                    Ok((result,previous))
                }).await {Ok(result)=>result?,Err(_)=>return Err(ai_connection::AiError::Malformed)};
                if (visual&&result["new_images"].as_u64().unwrap_or(0)>0)||(captions&&result["items"].as_array().is_some_and(|items|!items.is_empty())) {
                    let allowed=editor_ai_visual_approval::authorize(&app,&window,&id,&revision,generation,&cancel,&result,auto_approval_generation,captions,None).await?;
                    if !allowed {
                        if let Some(previous)=previous {engine.lock().unwrap().visuals=previous;}
                        return Ok(serde_json::json!({"visual_error":"Permission was declined or expired. No requested context was sent. Continue without it; do not retry this message.","new_images":0}));
                    }
                }
                let state:State<AppState>=app.state();
                {let _mutation=state.20.lock().unwrap();ai_editor_guard(&state,&revision,generation,&cancel).map_err(|_|ai_connection::AiError::Canceled)?;}
                {let mut jobs=state.25.lock().unwrap();if let Some(job)=jobs.get_mut(&id) {job.phase="requesting";}}
                Ok(result)
            }
        },text_sink,thinking_sink,tool_sink,round_sink).await {Ok(v)=>v,Err(e)=>return Err(e.request_message().to_owned())};
        let (calls,workflows,expected,fingerprint)={let engine=engine.lock().unwrap();for workflow in &engine.workflows {kelios_ai_contract::validate_workflow(&engine.candidate,workflow)?;} (engine.calls.clone(),engine.workflows.clone(),engine.candidate.clone(),engine.fingerprint.clone())};
        if cancel.load(Ordering::Acquire) {return Err("AI request canceled or stale".into());}
        {let state:State<AppState>=app.state();let _mutation=state.20.lock().unwrap();ai_editor_guard(&state,&revision,generation,&cancel)?;}
        let proposal=if calls.is_empty() {None}else {
            let result=prepare_editor_ai_tools(request_id.clone(),calls,revision.clone(),app.clone(),window.clone()).await;
            if !result.ok {return Err("Proposed changes failed final validation; nothing was applied.".into());}
            let preview=result.data.ok_or("proposal unavailable")?;
            let state:State<AppState>=app.state();let _mutation=state.20.lock().unwrap();ai_editor_guard(&state,&revision,generation,&cancel)?;
            let prepared=state.21.lock().unwrap().get(&preview.proposal_id).cloned().ok_or("proposal unavailable")?;
            if prepared.candidate!=expected || prepared.fingerprint!=fingerprint {prepared.cancel.store(true,Ordering::Release);return Err("Source or candidate changed; request a new proposal.".into());}
            let key=ai_connection::credentials::read(&state.24.lock().unwrap().credential_target()).map_err(|_|"credential unavailable")?.ok_or("credential removed")?;
            if key.fingerprint()!=credential_anchor {prepared.cancel.store(true,Ordering::Release);return Err("AI credential changed; request a new proposal.".into());}
            let style_export_quality={let engine=engine.lock().unwrap();let data=engine.creator.lock().unwrap();
                engine.calls.iter().rev().find(|call|call.name=="apply_style_preset").and_then(|call|call.arguments["id"].as_str()).and_then(|id|data.applied_presets.get(id)).map(|preset|preset.export_quality.clone())};
            *prepared.ai_scope.lock().unwrap()=Some(AiProposalScope {style_export_quality,auto_approval_generation,analyzed,generation,credential_fingerprint:credential_anchor,applied_revision:None});
            Some(preview)
        };
        let tool_activity={let state:State<AppState>=app.state();let jobs=state.25.lock().unwrap();jobs.get(&request_id).map(|job|job.tool_activity.clone()).unwrap_or_default()};
        let mut response_rounds={let state:State<AppState>=app.state();let jobs=state.25.lock().unwrap();jobs.get(&request_id).map(|job|job.response_rounds.clone()).unwrap_or_default()};
        if let Some(last)=response_rounds.last_mut(){last.text=output.message.clone();}
        Ok::<_,String>(AiEditResult {response_rounds,tool_activity,workflows,workflow_revision:revision.clone(),auto_apply:auto_approval_generation.is_some(),request_id:request_id.clone(),message:output.message,thinking:output.thinking,model,providers:output.providers,usage:output.usage,proposal})
    }.await;
    watcher.abort();
    if result.is_err(){cancel.store(true,Ordering::Release);}
    {
        let state: State<AppState> = app.state();
        // Let any already-authorized atomic preset write finish and record
        // its outcome before retiring the request or reporting a failure.
        let _mutation=state.20.lock().unwrap();
        let completed_preset_change=state.25.lock().unwrap().remove(&request_id).is_some_and(|job|job.preset_changes);
        if completed_preset_change {
            if let Err(error)=&mut result {error.push_str(" A requested style preset change already completed; pending project edits were not applied.");}
        }
        if result.is_err() {
            cancel.store(true, Ordering::Release);
            state.22.lock().unwrap().remove(&request_id);
            if let Some(p) = state.21.lock().unwrap().remove(&request_id) {
                p.cancel.store(true, Ordering::Release);
            }
        }
    }
    match result {
        Ok(value) => OpResult::ok(value),
        Err(e) => OpResult::err(e),
    }
}
