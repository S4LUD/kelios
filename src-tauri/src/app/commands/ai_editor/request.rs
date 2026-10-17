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
                permission
                    .transcript
                    .as_ref()
                    .is_some_and(|(id, _, _)| id == &t.id)
            })
            .flat_map(|t| &t.segments)
            .flat_map(|s| &s.words)
            .filter(|w| {
                permission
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
            request.cancel.clone(),
            policy,
            config,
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
        cancel,
        policy,
        config,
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
        Ok::<_, String>(AiPlanEngine {
            candidate: current.project.clone(),
            base: current.project,
            permission,
            approved_words,
            calls: vec![],
            store,
            folder,
            id: init_id,
            fingerprint,
            _source_leases: leases,
            render_cache: Default::default(),
        })
    });
    let result=async {
        let engine=match tokio::time::timeout(std::time::Duration::from_secs(30),engine_task).await {
            Ok(Ok(Ok(v)))=>v,
            Ok(Ok(Err(e)))=>return Err(e),
            Ok(Err(_))=>return Err("Local context preparation worker failed; nothing was applied.".into()),
            Err(_)=>{cancel.store(true,Ordering::Release);return Err("Project media verification exceeded 30 seconds; nothing was applied.".into());}
        };
        let initial=kelios_ai_contract::read(&engine.base,kelios_ai_contract::validate_call("get_project",serde_json::json!({}))?,&engine.permission)?;
        let mut context=serde_json::json!({"project":initial,"selected_clip":selected,"omissions":"No filenames, paths, private notes or teleprompter. No media unless explicitly approved below. Additional metadata is paginated."});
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
        let analyzed=context.get("approved_analysis").is_some();
        let transcript=engine.permission.transcript.is_some();let engine=Arc::new(Mutex::new(engine));
        {let state:State<AppState>=app.state();if let Some(job)=state.25.lock().unwrap().get_mut(&request_id) {job.phase="requesting";};}
        let dispatch_engine=engine.clone();let dispatch_app=app.clone();let dispatch_id=request_id.clone();let dispatch_revision=revision.clone();let dispatch_cancel=cancel.clone();
        let text_app=app.clone();let text_window=window.clone();let text_id=request_id.clone();let text_cancel=cancel.clone();
        let text_sink:Arc<dyn Fn(&str)+Send+Sync>=Arc::new(move |text| {
            if text.len()>16384 || text_cancel.load(Ordering::Acquire) {return;}
            push_ai_stream_update(&text_app,&text_window,&text_id,Some(text),None);
        });
        let thought_app=app.clone();let thought_window=window.clone();let thought_id=request_id.clone();let thought_cancel=cancel.clone();
        let thinking_sink:Arc<dyn Fn(&str)+Send+Sync>=Arc::new(move |text| {
            if text.len()>16384 || thought_cancel.load(Ordering::Acquire) {return;}
            push_ai_stream_update(&thought_app,&thought_window,&thought_id,None,Some(text));
        });
        let output=match tokio::time::timeout(std::time::Duration::from_secs(120),ai_connection::planner::plan(ai_connection::planner::PlanningInput {conversation,images,config,key,model:model.clone(),instruction,context,allow_transcript:transcript,cancel:cancel.clone(),routing_policy:policy},move |call| {
            let engine=dispatch_engine.clone();let app=dispatch_app.clone();let id=dispatch_id.clone();let revision=dispatch_revision.clone();let cancel=dispatch_cancel.clone();
            async move {
                match tauri::async_runtime::spawn_blocking(move || {
                    let state:State<AppState>=app.state();
                    {let _mutation=state.20.lock().unwrap();ai_editor_guard(&state,&revision,generation,&cancel).map_err(|_|ai_connection::AiError::Canceled)?;}
                    {let mut jobs=state.25.lock().unwrap();if let Some(job)=jobs.get_mut(&id) {job.phase="validating";job.calls+=1;}}
                    let result=engine.lock().unwrap().dispatch(call,&cancel).map_err(|_|ai_connection::AiError::Malformed);
                    {let mut jobs=state.25.lock().unwrap();if let Some(job)=jobs.get_mut(&id) {job.phase="requesting";}}
                    result
                }).await {Ok(result)=>result,Err(_)=>Err(ai_connection::AiError::Malformed)}
            }
        },text_sink,thinking_sink)).await {Ok(Ok(v))=>v,Ok(Err(e))=>return Err(e.message().to_owned()),Err(_)=>return Err("AI planning timed out; nothing was applied.".into())};
        let (calls,expected,fingerprint)={let engine=engine.lock().unwrap();(engine.calls.clone(),engine.candidate.clone(),engine.fingerprint.clone())};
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
            *prepared.ai_scope.lock().unwrap()=Some(AiProposalScope {auto_approval_generation,analyzed,generation,credential_fingerprint:credential_anchor,applied_revision:None});
            Some(preview)
        };
        Ok::<_,String>(AiEditResult {auto_apply:auto_approval_generation.is_some(),request_id:request_id.clone(),message:output.message,thinking:output.thinking,model,providers:output.providers,usage:output.usage,proposal})
    }.await;
    watcher.abort();
    {
        let state: State<AppState> = app.state();
        state.25.lock().unwrap().remove(&request_id);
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
