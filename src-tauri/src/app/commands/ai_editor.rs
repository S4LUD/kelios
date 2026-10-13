#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct AiTranscriptGrant {
    transcript: String,
    start: String,
    end: String,
}
struct AiEditRequest {
    auto_approval_generation: Option<u64>,
    analysis: Option<Arc<EditorAnalysisAttachment>>,
    send_frames: bool,
    conversation: Vec<ai_connection::planner::ConversationTurn>,
    revision: EditorRevision,
    generation: u64,
    credential_fingerprint: String,
    instruction: String,
    selected_clip: Option<String>,
    grant: Option<AiTranscriptGrant>,
    cancel: Arc<AtomicBool>,
    started: bool,
    created: std::time::Instant,
    phase: &'static str,
    calls: u32,
    response_text: String,
    thinking_text: String,
    thinking_current: String,
    thinking_previous: String,
    stream_sequence: u64,
}
struct AiProposalScope {
    auto_approval_generation: Option<u64>,
    analyzed: bool,
    generation: u64,
    credential_fingerprint: String,
    applied_revision: Option<EditorRevision>,
}
#[derive(Serialize)]
struct AiEditRequestStatus {
    phase: &'static str,
    calls: u32,
    response_text: String,
}
#[derive(Serialize)]
struct AiEditResult {
    auto_apply: bool,
    request_id: String,
    message: String,
    thinking: String,
    model: String,
    providers: Vec<String>,
    usage: ai_connection::planner::Usage,
    proposal: Option<EditorProposalPreview>,
}
#[derive(Serialize)]
struct AiFieldChange {
    target: String,
    field: String,
    before: serde_json::Value,
    after: serde_json::Value,
}
#[derive(Serialize)]
struct AiReview {
    changes: Vec<AiFieldChange>,
    total: usize,
    offset: usize,
    before_duration: String,
    after_duration: String,
    generated_assets: usize,
    before_canvas: Option<(u32, u32)>,
    after_canvas: Option<(u32, u32)>,
    affected_tracks: Vec<(String, usize)>,
    warnings: Vec<&'static str>,
}

fn ai_request_permission(
    project: &ProjectManifest,
    grant: &Option<AiTranscriptGrant>,
) -> Result<kelios_ai_contract::ReadPermission, String> {
    let transcript = if let Some(grant) = grant {
        let (start, end) = (
            kelios_ai_contract::Ticks(grant.start.clone()).value()?,
            kelios_ai_contract::Ticks(grant.end.clone()).value()?,
        );
        if start >= end
            || end > project.duration_ticks
            || !project.transcripts.iter().any(|t| t.id == grant.transcript)
        {
            return Err("invalid transcript permission range".into());
        }
        Some((grant.transcript.clone(), start, end))
    } else {
        None
    };
    Ok(kelios_ai_contract::ReadPermission { transcript })
}
fn ai_editor_guard(
    state: &AppState,
    revision: &EditorRevision,
    generation: u64,
    cancel: &AtomicBool,
) -> Result<(), String> {
    if cancel.load(Ordering::Acquire)
        || !state.18.lock().unwrap().editor_active
        || recording_blocks_editor_actions(&state)
    {
        return Err("AI request canceled or editor unavailable".into());
    }
    let current = state.10.lock().unwrap();
    let current = current.as_ref().ok_or("editor project closed")?;
    revision.require_current(&current.edit_revision)?;
    if state.24.lock().unwrap().generation != generation {
        return Err("AI connection changed".into());
    }
    Ok(())
}
#[tauri::command]
async fn begin_ai_editor_request(
    analysis_grant: Option<EditorAnalysisGrant>,
    instruction: String,
    conversation: Option<Vec<ai_connection::planner::ConversationTurn>>,
    expected_revision: EditorRevision,
    send_project_structure: bool,
    transcript_grant: Option<AiTranscriptGrant>,
    selected_clip: Option<String>,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<String> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted Windows editor required");
    }
    if let Err(e) = native_feature_access(&app).await.require(licensing::policy::Feature::AiEditing) { return OpResult::err(e); }
    if !send_project_structure {
        return OpResult::err("Approve sending this instruction and project structure first.");
    }
    if instruction.trim().is_empty() || instruction.len() > 8192 {
        return OpResult::err("Enter an instruction up to 8 KiB.");
    }
    let conversation=conversation.unwrap_or_default();
    if ai_connection::planner::validate_conversation(&conversation).is_err() {return OpResult::err("Conversation exceeds the safe request limits.");}
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let _mutation = state.20.lock().unwrap();
        let current = state
            .10
            .lock()
            .unwrap()
            .clone()
            .ok_or("no editor project")?;
        let runtime = state.24.lock().unwrap();
        ai_editor_guard_without_config(&state, &expected_revision)?;
        if runtime.running.is_some() {return Err("Finish or cancel the connection test before sending a message.".into());}
        if !runtime.has_key || runtime.model.trim().is_empty() || runtime.active_profile.is_none() {
            return Err("Save a model and API key before sending a message.".into());
        }
        // The actual request checks model limits, authenticated response shape,
        // every tool call and proposal revision. A synthetic probe is optional,
        // not a persistent permission required after every restart/model switch.
        runtime.config.validate().map_err(|e|e.message().to_owned())?;
        if state
            .14
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|t| t.outcome.lock().unwrap().is_none())
        {
            return Err("Finish or cancel export before requesting AI edits.".into());
        }
        let analysis = approved_editor_analysis(&analysis_grant, &expected_revision)?;
        let transcript_grant=if let Some(evidence)=analysis.as_ref().filter(|a|a.evidence["evidence"]["kind"]=="stored_transcript") {
            Some(AiTranscriptGrant {transcript:evidence.evidence["evidence"]["transcript_id"].as_str().ok_or("transcript evidence missing")?.into(),
                start:evidence.evidence["timeline_start"].as_str().ok_or("transcript range missing")?.into(),
                end:evidence.evidence["timeline_end"].as_str().ok_or("transcript range missing")?.into()})
        }else{transcript_grant};
        ai_request_permission(&current.project, &transcript_grant)?;
        if selected_clip.as_ref().is_some_and(|id| {
            !current
                .project
                .tracks
                .iter()
                .any(|t| t.clips.iter().any(|c| &c.id == id))
        }) {
            return Err("selected clip changed".into());
        }
        let key = ai_connection::credentials::read(&runtime.credential_target())
            .map_err(|_| "secure credential unavailable")?
            .ok_or("AI credential unavailable")?;
        let mut requests = state.25.lock().unwrap();
        let mut retired = Vec::new();
        requests.retain(|id, r| {
            let keep = r.created.elapsed().as_secs() < 150
                && r.revision == expected_revision
                && !r.cancel.load(Ordering::Acquire);
            if !keep {
                r.cancel.store(true, Ordering::Release);
                retired.push(id.clone());
            }
            keep
        });
        {
            let mut preparations = state.22.lock().unwrap();
            for id in retired {
                preparations.remove(&id);
            }
        }
        if !requests.is_empty() {
            return Err("An editing request is already active.".into());
        }
        let id = uuid::Uuid::new_v4().to_string();
        let send_frames = analysis_grant.as_ref().is_some_and(|g| g.send_frames);
        let cancel = analysis.as_ref().map(|e|e.cancel.clone()).unwrap_or_else(||Arc::new(AtomicBool::new(false)));
        requests.insert(
            id.clone(),
            AiEditRequest {
                auto_approval_generation: ai_auto_approval_snapshot(&app)?,
                analysis,
                send_frames,
                revision: expected_revision.clone(),
                generation: runtime.generation,
                credential_fingerprint: key.fingerprint(),
                instruction,
                conversation,
                selected_clip,
                grant: transcript_grant,
                cancel: cancel.clone(),
                started: false,
                created: std::time::Instant::now(),
                phase: "preparing",
                calls: 0,
                response_text: String::new(),
                thinking_text: String::new(),
                thinking_current: String::new(),
                thinking_previous: String::new(),
                stream_sequence: 0,
            },
        );
        state.22.lock().unwrap().insert(
            id.clone(),
            EditorPreparationRequest {
                cancel,
                started: false,
                revision: expected_revision,
                created: std::time::Instant::now(),
            },
        );
        Ok::<_, String>(id)
    })
    .await
    {
        Ok(Ok(id)) => OpResult::ok(id),
        Ok(Err(e)) => OpResult::err(e),
        Err(_) => OpResult::err("Could not begin AI editing request."),
    }
}
fn ai_editor_guard_without_config(
    state: &AppState,
    revision: &EditorRevision,
) -> Result<(), String> {
    if !state.18.lock().unwrap().editor_active || recording_blocks_editor_actions(&state) {
        return Err("Stop recording and open the editor first.".into());
    }
    revision.require_current(
        &state
            .10
            .lock()
            .unwrap()
            .as_ref()
            .ok_or("editor closed")?
            .edit_revision,
    )
}

struct AiPlanEngine {
    base: ProjectManifest,
    candidate: ProjectManifest,
    permission: kelios_ai_contract::ReadPermission,
    approved_words: std::collections::HashSet<String>,
    calls: Vec<EditorAiToolCall>,
    store: EditorTransactionStore,
    folder: String,
    id: String,
    fingerprint: String,
    _source_leases: Vec<std::fs::File>,
    render_cache: std::cell::RefCell<BTreeMap<String, Vec<u8>>>,
}
impl AiPlanEngine {
    fn dispatch(
        &mut self,
        call: ai_connection::planner::ToolCall,
        cancel: &AtomicBool,
    ) -> Result<serde_json::Value, String> {
        let validated = kelios_ai_contract::validate_call(&call.name, call.arguments.clone())?;
        let read = kelios_ai_contract::capabilities()
            .iter()
            .find(|c| c.name == call.name)
            .is_some_and(|c| c.access == kelios_ai_contract::Access::Read);
        if read {
            let mut project = self.candidate.clone();
            let mut permission = kelios_ai_contract::ReadPermission::default();
            if let Some((id, _, _)) = &self.permission.transcript {
                for t in &mut project.transcripts {
                    t.segments
                        .iter_mut()
                        .for_each(|s| s.words.retain(|w| self.approved_words.contains(&w.id)));
                    t.segments.retain(|s| !s.words.is_empty());
                }
                if let Some(t) = project.transcripts.iter().find(|t| &t.id == id) {
                    let start = t
                        .segments
                        .iter()
                        .flat_map(|s| &s.words)
                        .map(|w| w.start_ticks)
                        .min();
                    let end = t
                        .segments
                        .iter()
                        .flat_map(|s| &s.words)
                        .map(|w| w.end_ticks)
                        .max();
                    if let (Some(start), Some(end)) = (start, end) {
                        permission.transcript = Some((id.clone(), start, end));
                    }
                }
            }
            if let kelios_ai_contract::ValidatedCall::Drawings(args) = &validated {
                if project.drawing_document(&args.asset.0).is_none() {
                    let asset = project
                        .assets
                        .iter()
                        .find(|a| a.id == args.asset.0 && a.kind == AssetKind::Annotations)
                        .ok_or("annotation asset unavailable")?;
                    let bytes = editor_read_bounded(
                        &editor_scoped_path(&self.store.assets, &asset.relative_path, false)?,
                        4 * 1024 * 1024,
                    )?;
                    let document =
                        serde_json::from_slice(&bytes).map_err(|_| "invalid drawing sidecar")?;
                    project
                        .apply_edit(EditOperation::SetDrawingDocument {
                            asset_id: args.asset.0.clone(),
                            document,
                        })
                        .map_err(|_| "unsupported drawing document")?;
                }
            }
            return kelios_ai_contract::read(&project, validated, &permission);
        }
        let mut calls = self.calls.clone();
        calls.push(EditorAiToolCall {
            name: call.name,
            arguments: call.arguments,
        });
        let steps = editor_ai_steps(calls.clone(), &self.base, &self.permission)?;
        let (candidate, _) = compile_editor_steps(
            &self.base,
            &steps,
            &self.id,
            &self.folder,
            |svg| {
                let hash = editor_digest(svg.as_bytes());
                if let Some(bytes) = self.render_cache.borrow().get(&hash) {
                    return Ok(bytes.clone());
                }
                let path = self
                    .store
                    .records
                    .join(format!("render-{}.png", uuid::Uuid::new_v4()));
                let result = kelios_encode::render_svg_asset(svg.as_bytes(), &path)
                    .map_err(|_| "Could not render proposed element".to_owned())
                    .and_then(|_| editor_read_bounded(&path, MAX_TRANSACTION_PAYLOAD as u64));
                let _ = std::fs::remove_file(path);
                let bytes = result?;
                if self
                    .render_cache
                    .borrow()
                    .values()
                    .map(Vec::len)
                    .sum::<usize>()
                    + bytes.len()
                    > MAX_TRANSACTION_PAYLOAD
                {
                    return Err("generated preview exceeds limits".into());
                }
                self.render_cache.borrow_mut().insert(hash, bytes.clone());
                Ok(bytes)
            },
            cancel,
        )?;
        self.calls = calls;
        self.candidate = candidate;
        Ok(
            serde_json::json!({"validated_in_sandbox":true,"saved_project_changed":false,"pending_operations":self.calls.len(),"candidate_duration_ticks":self.candidate.duration_ticks.to_string()}),
        )
    }
}

#[tauri::command]
async fn run_ai_editor_request(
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
            .map_err(|_| "Could not resolve the project's generated-assets folder; nothing was applied.")?;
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

fn push_ai_stream_update(app:&tauri::AppHandle,window:&tauri::WebviewWindow,id:&str,text:Option<&str>,thinking:Option<&str>) {
    let state:State<AppState>=app.state();
    let payload={
        let mut jobs=state.25.lock().unwrap();
        let Some(job)=jobs.get_mut(id) else {return;};
        if job.cancel.load(Ordering::Acquire) {return;}
        let next_thinking=thinking.map(|t| {
            if t.is_empty() && !job.thinking_current.is_empty() {
                job.thinking_previous=ai_connection::provider::bounded_thinking([job.thinking_previous.as_str(),job.thinking_current.as_str()]);
                job.thinking_current.clear();
            } else {job.thinking_current=t.to_owned();}
            ai_connection::provider::bounded_thinking([job.thinking_previous.as_str(),job.thinking_current.as_str()])
        });
        let changed=text.is_some_and(|t|t!=job.response_text)||next_thinking.as_ref().is_some_and(|t|t!=&job.thinking_text);
        if !changed {return;}
        if let Some(text)=text {job.response_text=text.to_owned();}
        if let Some(thinking)=next_thinking {job.thinking_text=thinking;}
        job.stream_sequence=job.stream_sequence.saturating_add(1);
        serde_json::json!({"request_id":id,"sequence":job.stream_sequence.to_string(),"text":job.response_text,"thinking":job.thinking_text})
    };
    // Explicit target: never broadcast reasoning to other app windows.
    let _=tauri::Emitter::emit_to(window,tauri::EventTarget::WebviewWindow {label:window.label().to_owned()},"kelios-ai-stream",payload);
}

#[tauri::command]
fn get_ai_editor_request_status(
    request_id: String,
    state: State<AppState>,
    window: tauri::WebviewWindow,
) -> OpResult<AiEditRequestStatus> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted editor required");
    }
    let jobs = state.25.lock().unwrap();
    match jobs.get(&request_id) {
        Some(r) => OpResult::ok(AiEditRequestStatus {
            phase: if r.cancel.load(Ordering::Acquire) {
                "canceled"
            } else {
                r.phase
            },
            calls: r.calls,
            response_text: if r.cancel.load(Ordering::Acquire) {String::new()} else {r.response_text.clone()},
        }),
        None => OpResult::ok(AiEditRequestStatus {
            phase: "finished",
            calls: 0,
            response_text: String::new(),
        }),
    }
}
#[tauri::command]
async fn cancel_ai_editor_request(
    request_id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted editor required");
    }
    {
        let state: State<AppState> = app.state();
        if let Some(r) = state.25.lock().unwrap().remove(&request_id) {
            r.cancel.store(true, Ordering::Release);
        };
    }
    cancel_editor_proposal(request_id, app, window).await
}

fn ai_proposal(state: &AppState, id: &str) -> Result<Arc<EditorPreparedProposal>, String> {
    let p = state
        .21
        .lock()
        .unwrap()
        .get(id)
        .cloned()
        .ok_or("proposal unavailable")?;
    let generation = {
        let scope = p.ai_scope.lock().unwrap();
        scope.as_ref().ok_or("not an AI proposal")?.generation
    };
    ai_editor_guard(state, &p.revision, generation, &p.cancel)?;
    if p.created.elapsed().as_secs() >= 900 {
        return Err("proposal expired".into());
    }
    Ok(p)
}
fn ai_changes(
    before: &ProjectManifest,
    after: &ProjectManifest,
    offset: usize,
    limit: usize,
) -> (usize, Vec<AiFieldChange>) {
    let before = serde_json::to_value(before).unwrap();
    let after = serde_json::to_value(after).unwrap();
    let mut total = 0;
    let mut page = Vec::new();
    fn diff(
        path: String,
        b: &serde_json::Value,
        a: &serde_json::Value,
        total: &mut usize,
        page: &mut Vec<AiFieldChange>,
        offset: usize,
        limit: usize,
    ) {
        if b == a {
            return;
        }
        if let (Some(b), Some(a)) = (b.as_object(), a.as_object()) {
            let keys: std::collections::BTreeSet<_> = b.keys().chain(a.keys()).collect();
            for key in keys {
                diff(
                    format!("{path}/{key}"),
                    b.get(key).unwrap_or(&serde_json::Value::Null),
                    a.get(key).unwrap_or(&serde_json::Value::Null),
                    total,
                    page,
                    offset,
                    limit,
                );
            }
            return;
        }
        if let (Some(b), Some(a)) = (b.as_array(), a.as_array()) {
            if b.iter()
                .chain(a)
                .all(|v| v.get("id").and_then(|v| v.as_str()).is_some())
            {
                let before: BTreeMap<_, _> =
                    b.iter().map(|v| (v["id"].as_str().unwrap(), v)).collect();
                let after: BTreeMap<_, _> =
                    a.iter().map(|v| (v["id"].as_str().unwrap(), v)).collect();
                let keys: std::collections::BTreeSet<_> =
                    before.keys().chain(after.keys()).collect();
                for id in keys {
                    diff(
                        format!("{path}/{id}"),
                        before.get(id).copied().unwrap_or(&serde_json::Value::Null),
                        after.get(id).copied().unwrap_or(&serde_json::Value::Null),
                        total,
                        page,
                        offset,
                        limit,
                    );
                }
                return;
            }
        }
        if *total >= offset && page.len() < limit {
            page.push(AiFieldChange {
                target: path.clone(),
                field: path.rsplit('/').next().unwrap_or("").into(),
                before: b.clone(),
                after: a.clone(),
            });
        }
        *total += 1;
    }
    diff(
        "project".into(),
        &before,
        &after,
        &mut total,
        &mut page,
        offset,
        limit,
    );
    (total, page)
}
fn ai_affected_tracks(before: &ProjectManifest, after: &ProjectManifest) -> Vec<(String, usize)> {
    let old: BTreeMap<_, _> = before.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
    let new: BTreeMap<_, _> = after.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
    let ids: std::collections::BTreeSet<_> = old.keys().chain(new.keys()).collect();
    ids.into_iter()
        .filter_map(|id| {
            let a = old.get(id).copied();
            let b = new.get(id).copied();
            let count = b.map_or(0, |t| {
                t.clips
                    .iter()
                    .filter(|c| a.is_none_or(|previous| !previous.clips.contains(c)))
                    .count()
            }) + a.map_or(0, |t| {
                t.clips
                    .iter()
                    .filter(|c| b.is_none_or(|next| !next.clips.iter().any(|n| n.id == c.id)))
                    .count()
            });
            (count > 0 || a.map(|t| t.muted) != b.map(|t| t.muted))
                .then(|| (b.or(a).unwrap().kind.stable_name().to_owned(), count))
        })
        .collect()
}
#[tauri::command]
async fn get_ai_proposal_review(
    proposal_id: String,
    offset: usize,
    limit: usize,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<AiReview> {
    if !editor_proposal_caller_allowed(&window) || limit == 0 || limit > 20 || offset > 1_000_000 {
        return OpResult::err("invalid review request");
    }
    match tauri::async_runtime::spawn_blocking(move || {
        let state:State<AppState>=app.state();let p={let _mutation=state.20.lock().unwrap();ai_proposal(&state,&proposal_id)?};
        let (total,changes)=ai_changes(&p.original,&p.candidate,offset,limit);
        let source=p.original.recording_source_asset_id.as_ref().and_then(|id|p.original.assets.iter().find(|a|&a.id==id)).or_else(||p.original.assets.iter().find(|a|a.kind==AssetKind::Video));
        let dims=source.and_then(|s|editor_scoped_path(&p.store.assets,&s.relative_path,false).ok()).and_then(|path|kelios_encode::probe_media(&path).ok()).and_then(|p|p.width.zip(p.height));
        let affected_tracks=ai_affected_tracks(&p.original,&p.candidate);
        let evidence_warning=if p.ai_scope.lock().unwrap().as_ref().is_some_and(|scope|scope.analyzed){"Only explicitly approved range evidence was supplied; inference is not verified cleanup."}else{"Metadata-only request: no frame/audio analysis was performed."};
        Ok::<_,String>(AiReview {changes,total,offset,before_duration:p.original.duration_ticks.to_string(),after_duration:p.candidate.duration_ticks.to_string(),generated_assets:p.assets.len(),before_canvas:dims.map(|(w,h)|p.original.output_canvas.dimensions(w,h)),after_canvas:dims.map(|(w,h)|p.candidate.output_canvas.dimensions(w,h)),affected_tracks,warnings:vec!["Original media remains unchanged. Apply is one Undo step; Undo history is session-only.","Source-owned camera, mic/system audio, cursor, drawings and zoom follow primary timeline edits.",evidence_warning]})
    }).await {Ok(Ok(v))=>OpResult::ok(v),Ok(Err(e))=>OpResult::err(e),Err(_)=>OpResult::err("Review failed")}
}
#[tauri::command]
async fn get_ai_proposal_preview(
    proposal_id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<EditorSession> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted editor required");
    }
    match tauri::async_runtime::spawn_blocking(move || {
        use base64::Engine as _;
        let state: State<AppState> = app.state();
        let _mutation = state.20.lock().unwrap();
        let p = ai_proposal(&state, &proposal_id)?;
        let mut session = state.10.lock().unwrap().clone().ok_or("editor closed")?;
        session.project = p.candidate.clone();
        for generated in &p.assets {
            if generated.bytes.len() > MAX_TRANSACTION_PAYLOAD
                || !generated.bytes.starts_with(b"\x89PNG\r\n\x1a\n")
            {
                return Err("invalid generated preview image".into());
            }
            let asset = session
                .project
                .assets
                .iter()
                .find(|a| a.relative_path == generated.relative_path)
                .ok_or("preview asset unavailable")?;
            session.asset_paths.push(EditorAssetPath {
                asset_id: asset.id.clone(),
                path: format!(
                    "data:image/png;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(&generated.bytes)
                ),
                thumbnail_path: None,
            });
        }
        Ok::<_, String>(session)
    })
    .await
    {
        Ok(Ok(v)) => OpResult::ok(v),
        Ok(Err(e)) => OpResult::err(e),
        Err(_) => OpResult::err("Comparison preview failed"),
    }
}
#[tauri::command]
async fn undo_ai_editor_proposal(
    proposal_id: String,
    expected_revision: EditorRevision,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<EditorSession> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted editor required");
    }
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let _mutation = state.20.lock().unwrap();
        let current = state.10.lock().unwrap().clone().ok_or("editor closed")?;
        expected_revision.require_current(&current.edit_revision)?;
        ai_editor_guard_without_config(&state, &expected_revision)?;
        if state
            .14
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|t| t.outcome.lock().unwrap().is_none())
        {
            return Err("Finish export before undoing an AI proposal.".into());
        }
        let p = state
            .21
            .lock()
            .unwrap()
            .get(&proposal_id)
            .cloned()
            .ok_or("proposal unavailable")?;
        if p.ai_scope
            .lock()
            .unwrap()
            .as_ref()
            .is_none_or(|scope| scope.applied_revision.as_ref() != Some(&expected_revision))
        {
            return Err(
                "This is no longer the latest applied proposal; use normal History.".into(),
            );
        }
        let result = restore_editor_history_steps_locked(true, 1, app.clone(), &state);
        if !result.ok {
            return Err(result.error.unwrap_or("Undo failed".into()));
        }
        let session = state
            .10
            .lock()
            .unwrap()
            .clone()
            .ok_or("editor closed".to_owned());
        session
    })
    .await
    {
        Ok(Ok(v)) => OpResult::ok(v),
        Ok(Err(e)) => OpResult::err(e),
        Err(_) => OpResult::err("Undo failed"),
    }
}

#[cfg(test)]
mod ai_editor_tests {
    use super::*;
    struct Fixture {
        root: PathBuf,
    }
    impl Fixture {
        fn engine(permission: kelios_ai_contract::ReadPermission) -> (Self, AiPlanEngine) {
            let root =
                std::env::temp_dir().join(format!("kelios-ai-editor-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(root.join("assets")).unwrap();
            let mut base = ProjectManifest::new("private-project-name", 6.0, 30);
            for (kind, path) in [
                (TrackKind::Screen, "screen.mp4"),
                (TrackKind::Camera, "camera.mp4"),
                (TrackKind::Microphone, "mic.wav"),
            ] {
                base.add_recording_track(kind, path);
                std::fs::write(
                    root.join("assets").join(path),
                    b"immutable synthetic source",
                )
                .unwrap();
            }
            base.transcripts.push(TranscriptTrack {
                id: "t".into(),
                language: "en".into(),
                source_track_id: Some("track-screen".into()),
                segments: vec![
                    TranscriptSegment {
                        id: "private1".into(),
                        start_ticks: 0,
                        end_ticks: 1_000_000,
                        linked_media: true,
                        words: vec![TranscriptWord {
                            id: "hidden1".into(),
                            text: "CANARY_PRIVATE_BEFORE".into(),
                            start_ticks: 0,
                            end_ticks: 1_000_000,
                        }],
                    },
                    TranscriptSegment {
                        id: "approved".into(),
                        start_ticks: 2_000_000,
                        end_ticks: 3_000_000,
                        linked_media: true,
                        words: vec![TranscriptWord {
                            id: "approved-word".into(),
                            text: "Approved".into(),
                            start_ticks: 2_000_000,
                            end_ticks: 3_000_000,
                        }],
                    },
                    TranscriptSegment {
                        id: "private2".into(),
                        start_ticks: 4_000_000,
                        end_ticks: 5_000_000,
                        linked_media: true,
                        words: vec![TranscriptWord {
                            id: "hidden2".into(),
                            text: "CANARY_PRIVATE_AFTER".into(),
                            start_ticks: 4_000_000,
                            end_ticks: 5_000_000,
                        }],
                    },
                ],
            });
            let approved_words = if permission.transcript.is_some() {
                std::collections::HashSet::from(["approved-word".into()])
            } else {
                Default::default()
            };
            std::fs::write(
                root.join("project.json"),
                serde_json::to_vec(&base).unwrap(),
            )
            .unwrap();
            let store = EditorTransactionStore::new(
                root.join("project.json"),
                root.join("assets"),
                root.join("records"),
                false,
            )
            .unwrap();
            let (fingerprint, leases) = store
                .fingerprint(&base, &AtomicBool::new(false), true)
                .unwrap();
            let engine = AiPlanEngine {
                candidate: base.clone(),
                base,
                permission,
                approved_words,
                calls: vec![],
                store,
                folder: "generated".into(),
                id: uuid::Uuid::new_v4().to_string(),
                fingerprint,
                _source_leases: leases,
                render_cache: Default::default(),
            };
            (Self { root }, engine)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let target = self.root.canonicalize().unwrap();
            assert!(
                target.parent() == Some(std::env::temp_dir().canonicalize().unwrap().as_path())
            );
            assert!(target
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("kelios-ai-editor-"));
            let _ = std::fs::remove_dir_all(target);
        }
    }
    fn call(name: &str, arguments: serde_json::Value) -> ai_connection::planner::ToolCall {
        ai_connection::planner::ToolCall {
            name: name.into(),
            arguments,
        }
    }
    #[test]
    fn simulation_reads_evolving_candidate_but_never_changes_manifest_or_original_media() {
        let (_fixture, mut engine) = Fixture::engine(kelios_ai_contract::ReadPermission::default());
        let manifest = std::fs::read(&engine.store.manifest).unwrap();
        let before = engine.base.clone();
        engine
            .dispatch(
                call(
                    "set_video_adjustment",
                    serde_json::json!({"property":"brightness","value":15}),
                ),
                &AtomicBool::new(false),
            )
            .unwrap();
        engine
            .dispatch(
                call(
                    "set_track_speed",
                    serde_json::json!({"track":"track-screen","speed_milli":2000}),
                ),
                &AtomicBool::new(false),
            )
            .unwrap();
        let read = engine
            .dispatch(
                call("get_project", serde_json::json!({})),
                &AtomicBool::new(false),
            )
            .unwrap();
        assert_eq!(read["duration_ticks"], "3000000");
        assert_eq!(read["adjustments"]["brightness"], 15);
        assert_eq!(engine.base, before);
        assert_eq!(std::fs::read(&engine.store.manifest).unwrap(), manifest);
        assert_eq!(
            std::fs::read(engine.store.assets.join("screen.mp4")).unwrap(),
            b"immutable synthetic source"
        );
        let snapshot = engine.candidate.clone();
        assert!(engine
            .dispatch(
                call("remove_clip", serde_json::json!({"clip":"unknown"})),
                &AtomicBool::new(false)
            )
            .is_err());
        assert_eq!(engine.candidate, snapshot);
    }
    #[test]
    fn transcript_permissions_follow_word_identity_after_cuts_without_expanding_to_other_text() {
        let (_fixture, mut engine) = Fixture::engine(kelios_ai_contract::ReadPermission {
            transcript: Some(("t".into(), 2_000_000, 3_000_000)),
        });
        engine
            .dispatch(
                call(
                    "remove_ranges",
                    serde_json::json!({"ranges":[{"start":"0","end":"1000000"}]}),
                ),
                &AtomicBool::new(false),
            )
            .unwrap();
        let read=engine.dispatch(call("get_transcript",serde_json::json!({"transcript":"t","start":"1000000","end":"2000000","offset":0,"limit":50})),&AtomicBool::new(false)).unwrap();
        assert_eq!(read["items"][0]["text"], "Approved");
        assert_eq!(read["items"].as_array().unwrap().len(), 1);
        assert!(!read.to_string().contains("CANARY_PRIVATE"));
        assert!(engine.dispatch(call("get_transcript",serde_json::json!({"transcript":"t","start":"0","end":"5000000","offset":0,"limit":50})),&AtomicBool::new(false)).is_err());
        let (_fixture, mut denied) = Fixture::engine(kelios_ai_contract::ReadPermission::default());
        assert!(denied.dispatch(call("get_transcript",serde_json::json!({"transcript":"t","start":"0","end":"6000000","offset":0,"limit":50})),&AtomicBool::new(false)).is_err());
    }
    #[test]
    fn generated_preview_bytes_are_png_cached_and_never_published_to_project_assets() {
        let (_fixture, mut engine) = Fixture::engine(kelios_ai_contract::ReadPermission::default());
        engine.dispatch(call("set_text",serde_json::json!({"text":"Title","at":"0","alias":"title","replace_clip":null})),&AtomicBool::new(false)).unwrap();
        let png = engine
            .render_cache
            .borrow()
            .values()
            .next()
            .unwrap()
            .clone();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        engine
            .dispatch(
                call(
                    "patch_element",
                    serde_json::json!({"clip":"@title","opacity_milli":800}),
                ),
                &AtomicBool::new(false),
            )
            .unwrap();
        assert_eq!(engine.render_cache.borrow().len(), 1);
        assert!(!engine.store.assets.join("generated").exists());
        assert!(!std::fs::read_dir(&engine.store.records).unwrap().any(|p| p
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("render-")));
    }
    #[test]
    fn review_is_native_field_diff_with_pagination_not_a_model_summary() {
        let before = ProjectManifest::new("review", 6.0, 30);
        let mut after = before.clone();
        after.video_adjustments.brightness = 10;
        after.output_canvas.padding_percent = 5;
        let (total, first) = ai_changes(&before, &after, 0, 1);
        let (_, second) = ai_changes(&before, &after, 1, 1);
        assert_eq!(total, 2);
        assert_eq!(first.len(), 1);
        assert_eq!(second.len(), 1);
        assert_ne!(first[0].target, second[0].target);
        assert!(first
            .iter()
            .chain(&second)
            .any(|c| c.field == "brightness" && c.before == 0 && c.after == 10));
    }
    #[test]
    fn request_permission_and_owner_guard_reject_unauthorized_ranges_and_stale_native_state() {
        let (_fixture, engine) = Fixture::engine(kelios_ai_contract::ReadPermission::default());
        let bad = Some(AiTranscriptGrant {
            transcript: "t".into(),
            start: "0".into(),
            end: "7000000".into(),
        });
        assert!(ai_request_permission(&engine.base, &bad).is_err());
        let state = AppState::default();
        assert!(ai_editor_guard_without_config(&state, &EditorRevision::fresh()).is_err());
        assert!(
            ai_editor_guard(&state, &EditorRevision::fresh(), 0, &AtomicBool::new(true)).is_err()
        );
    }
    #[test]
    fn owned_request_rejects_changed_configuration_revision_and_closed_workspace() {
        let state = AppState::default();
        let revision = EditorRevision::fresh();
        state.18.lock().unwrap().editor_active = true;
        state.24.lock().unwrap().generation = 4;
        *state.10.lock().unwrap() = Some(EditorSession {
            edit_revision: revision.clone(),
            manifest_fingerprint: None,
            output_path: "owned".into(),
            project: ProjectManifest::new("owned", 6.0, 30),
            asset_paths: vec![],
            source_aspect_ratio: None,
            recovery_notice: None,
        });
        let cancel = AtomicBool::new(false);
        assert!(ai_editor_guard(&state, &revision, 4, &cancel).is_ok());
        state.24.lock().unwrap().generation = 5;
        assert!(ai_editor_guard(&state, &revision, 4, &cancel).is_err());
        state.24.lock().unwrap().generation = 4;
        state.10.lock().unwrap().as_mut().unwrap().edit_revision = revision.next().unwrap();
        assert!(ai_editor_guard(&state, &revision, 4, &cancel).is_err());
        state.10.lock().unwrap().as_mut().unwrap().edit_revision = revision.clone();
        state.18.lock().unwrap().editor_active = false;
        assert!(ai_editor_guard(&state, &revision, 4, &cancel).is_err());
    }
}
