#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct AiTranscriptGrant {
    transcript: String,
    start: String,
    end: String,
}
struct AiEditRequest {
    mentioned_items:serde_json::Value,
    response_rounds:Vec<AiResponseRound>,
    tool_activity:Vec<AiToolActivity>,
    preset_changes:bool,
    creator:Arc<Mutex<editor_ai_creator::CreatorContext>>,
    visual_approval:Option<editor_ai_visual_approval::VisualApproval>,
    visual_decision:Option<bool>,
    visual_denied:bool,
    captions_approved:bool,
    captions_denied:bool,
    visual_scope:Option<editor_ai_visual::VisualScope>,
    playhead_ticks:u64,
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
    active_tool: Option<String>,
    stream_sequence: u64,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct AiToolActivity {
    name:String,
    thinking_offset:usize,
    finished:bool,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct AiResponseRound {id:u32,text:String,thinking:String,tool_activity:Vec<AiToolActivity>}
fn record_ai_tool_activity(log:&mut Vec<AiToolActivity>,name:Option<&str>,thinking_offset:usize) {
    if let Some(name)=name {
        if log.len()<32 {log.push(AiToolActivity {name:name.into(),thinking_offset:thinking_offset.min(16384),finished:false});}
    }else if let Some(last)=log.last_mut() {last.finished=true;}
}
struct AiProposalScope {
    style_export_quality:Option<String>,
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
    response_rounds:Vec<AiResponseRound>,
    tool_activity:Vec<AiToolActivity>,
    workflows: Vec<kelios_ai_contract::EditorWorkflow>,
    workflow_revision: EditorRevision,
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
    Ok(kelios_ai_contract::ReadPermission { project_transcripts:grant.is_none(), transcript })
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
    selected_asset:Option<String>,
    mentioned_items:Option<Vec<editor_ai_timeline_mentions::TimelineMention>>,
    playhead_ticks:Option<String>,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<String> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted Windows editor required");
    }
    if let Err(e) = native_feature_access(&app).await.require(feature_policy::Feature::AiEditing) { return OpResult::err(e); }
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
                && !current.project.transcripts.iter().flat_map(|t|&t.segments).any(|s|format!("caption-segment:{}",s.id)==*id)
        }) {
            return Err("selected clip changed".into());
        }
        let key = ai_connection::credentials::read(&runtime.credential_target())
            .map_err(|_| "secure credential unavailable")?
            .ok_or("AI credential unavailable")?;
        if selected_asset.as_ref().is_some_and(|id|!current.project.assets.iter().any(|a|&a.id==id&&matches!(a.kind,AssetKind::Image|AssetKind::Video))) {return Err("Selected visual asset changed. Select it again.".into());}
        let at=playhead_ticks.as_ref().map(|v|kelios_ai_contract::Ticks(v.clone()).value()).transpose()?.unwrap_or(0).min(current.project.duration_ticks);
        let mentioned_items=editor_ai_timeline_mentions::resolve(&current.project,&mentioned_items.unwrap_or_default())?;
        let visual_scope=editor_ai_visual::VisualScope::focused(&current.project,selected_clip.as_deref(),selected_asset.as_deref(),at);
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
                mentioned_items,
                preset_changes:false,
                creator:Arc::new(Mutex::new(Default::default())),
                visual_approval:None,visual_decision:None,visual_denied:false,captions_approved:false,captions_denied:false,
                visual_scope,playhead_ticks:at,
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
                active_tool: None,
                tool_activity:vec![],
                response_rounds:vec![],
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

#[tauri::command]
async fn run_ai_editor_request(
    request_id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<AiEditResult> {
    editor_ai_request::run_ai_editor_request(request_id, app, window).await
}

fn push_ai_stream_update(app:&tauri::AppHandle,window:&tauri::WebviewWindow,id:&str,text:Option<&str>,thinking:Option<&str>,force:bool) {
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
        let round_changed=job.response_rounds.last().is_some_and(|round|text.is_some_and(|t|t!=round.text)||thinking.is_some_and(|t|t!=round.thinking));
        let changed=force||round_changed||text.is_some_and(|t|t!=job.response_text)||next_thinking.as_ref().is_some_and(|t|t!=&job.thinking_text);
        if !changed {return;}
        if let Some(text)=text {job.response_text=text.to_owned();}
        if let Some(thinking)=next_thinking {job.thinking_text=thinking;}
        if let Some(round)=job.response_rounds.last_mut() {
            if let Some(text)=text {round.text=text.to_owned();}
            if let Some(thinking)=thinking {round.thinking=thinking.to_owned();}
        }
        job.stream_sequence=job.stream_sequence.saturating_add(1);
        serde_json::json!({"request_id":id,"sequence":job.stream_sequence.to_string(),"text":job.response_text,"thinking":job.thinking_text,"active_tool":job.active_tool,"tool_activity":job.tool_activity,"response_rounds":job.response_rounds,"visual_approval":job.visual_approval})
    };
    // Explicit target: never broadcast reasoning to other app windows.
    let _=tauri::Emitter::emit_to(window,tauri::EventTarget::WebviewWindow {label:window.label().to_owned()},"kelios-ai-stream",payload);
}

fn push_ai_tool_activity(app:&tauri::AppHandle,window:&tauri::WebviewWindow,id:&str,name:Option<&str>) {
    {
        let state:State<AppState>=app.state();
        let mut jobs=state.25.lock().unwrap();
        let Some(job)=jobs.get_mut(id) else {return;};
        if job.cancel.load(Ordering::Acquire) {return;}
        let offset=job.thinking_text.len();
        record_ai_tool_activity(&mut job.tool_activity,name,offset);
        if let Some(round)=job.response_rounds.last_mut(){let offset=round.thinking.len();record_ai_tool_activity(&mut round.tool_activity,name,offset);}
        job.active_tool=name.map(str::to_owned);
    }
    push_ai_stream_update(app,window,id,None,None,true);
}

fn push_ai_round_start(app:&tauri::AppHandle,window:&tauri::WebviewWindow,id:&str) {
    {
        let state:State<AppState>=app.state();let mut jobs=state.25.lock().unwrap();
        let Some(job)=jobs.get_mut(id)else{return;};
        if job.cancel.load(Ordering::Acquire)||job.response_rounds.len()>=8{return;}
        job.response_rounds.push(AiResponseRound{id:job.response_rounds.len() as u32,text:String::new(),thinking:String::new(),tool_activity:vec![]});
        job.response_text.clear();job.active_tool=None;
    }
    push_ai_stream_update(app,window,id,None,None,true);
}

#[tauri::command]
fn reply_ai_visual_approval(request_id:String,approval_id:String,allow:bool,app:tauri::AppHandle,window:tauri::WebviewWindow)->OpResult<bool> {
    if !editor_proposal_caller_allowed(&window){return OpResult::err("trusted editor required");}
    let state:State<AppState>=app.state();let _mutation=state.20.lock().unwrap();
    let mut jobs=state.25.lock().unwrap();
    let Some(job)=jobs.get_mut(&request_id) else {return OpResult::err("Visual request expired.");};
    if job.cancel.load(Ordering::Acquire)||ai_editor_guard_without_config(&state,&job.revision).is_err()
        ||state.24.lock().unwrap().generation!=job.generation
        ||job.visual_approval.as_ref().is_none_or(|p|p.id!=approval_id)||job.visual_decision.is_some() {
        return OpResult::err("Visual request expired or changed.");
    }
    job.visual_decision=Some(allow);OpResult::ok(true)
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

#[tauri::command]
async fn get_ai_proposal_review(
    proposal_id: String,
    offset: usize,
    limit: usize,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<AiReview> {
    editor_ai_review::get_ai_proposal_review(proposal_id, offset, limit, app, window).await
}

#[tauri::command]
async fn get_ai_proposal_preview(
    proposal_id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<EditorSession> {
    editor_ai_review::get_ai_proposal_preview(proposal_id, app, window).await
}

#[tauri::command]
async fn undo_ai_editor_proposal(
    proposal_id: String,
    expected_revision: EditorRevision,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<EditorSession> {
    editor_ai_review::undo_ai_editor_proposal(proposal_id, expected_revision, app, window).await
}

#[cfg(test)]
mod ai_editor_tests {
    use super::*;
    #[test]
    fn ai_chat_activity_records_real_tool_order_without_arguments_or_outputs() {
        let mut log=vec![];
        record_ai_tool_activity(&mut log,Some("get_clips"),24);
        assert!(!log[0].finished);record_ai_tool_activity(&mut log,None,24);
        record_ai_tool_activity(&mut log,Some("adjust_clip_edge"),60);
        assert!(log[0].finished);assert!(!log[1].finished);
        let wire=serde_json::to_value(&log).unwrap();
        assert_eq!(wire[0]["name"],"get_clips");assert_eq!(wire[1]["thinking_offset"],60);
        assert_eq!(wire[0].as_object().unwrap().len(),3);
        for _ in 0..40 {record_ai_tool_activity(&mut log,Some("get_clips"),20000);}
        assert_eq!(log.len(),32);assert_eq!(log.last().unwrap().thinking_offset,16384);
    }
    struct Fixture {
        root: PathBuf,
    }
    impl Fixture {
        fn engine(permission: kelios_ai_contract::ReadPermission) -> (Self, AiPlanEngine) {
            Self::configured_engine(permission,|_|{})
        }
        fn configured_engine(permission: kelios_ai_contract::ReadPermission,configure:impl FnOnce(&mut ProjectManifest)) -> (Self, AiPlanEngine) {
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
            configure(&mut base);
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
                timeline_memory:editor_ai_timeline_memory::acquire(&base,&EditorRevision::fresh(),&AtomicBool::new(false)).unwrap(),
                creator:Arc::new(Mutex::new(Default::default())),
                candidate: base.clone(),
                base,
                permission,
                approved_words,
                calls: vec![],
            workflows: vec![],
                visuals:Default::default(),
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
    fn current_project_caption_reads_need_no_manual_track_grant() {
        let (_fixture,mut engine)=Fixture::engine(kelios_ai_contract::ReadPermission {project_transcripts:true,transcript:None});
        let before=engine.base.clone();
        let result=engine.dispatch(call("get_caption_segments",serde_json::json!({"offset":0,"limit":5})),&AtomicBool::new(false)).unwrap();
        assert_eq!(result["items"].as_array().unwrap().len(),3);
        assert!(result.to_string().contains("CANARY_PRIVATE_BEFORE"));assert!(result.to_string().contains("CANARY_PRIVATE_AFTER"));
        let words=engine.dispatch(call("get_transcript",serde_json::json!({"transcript":"t","start":"0","end":"6000000","offset":0,"limit":5})),&AtomicBool::new(false)).unwrap();
        assert_eq!(words["items"].as_array().unwrap().len(),3);assert_eq!(engine.base,before);assert_eq!(engine.candidate,before);
        assert!(ai_request_permission(&before,&None).unwrap().project_transcripts);
    }
    #[test]
    fn revision_cache_is_bypassed_for_pending_sandbox_edits() {
        let (_fixture,mut engine)=Fixture::engine(Default::default());
        let cancel=AtomicBool::new(false);
        let page=call("get_clips",serde_json::json!({"offset":0,"limit":5}));
        let before=engine.dispatch(page.clone(),&cancel).unwrap();
        assert_eq!(engine.dispatch(page.clone(),&cancel).unwrap(),before);
        let clip=engine.base.tracks[0].clips[0].id.clone();
        engine.dispatch(call("trim_end",serde_json::json!({"clip":clip,"removed":"1000000"})),&cancel).unwrap();
        let after=engine.dispatch(page.clone(),&cancel).unwrap();
        assert_ne!(after["items"][0]["duration_ticks"],before["items"][0]["duration_ticks"]);
        assert_eq!(engine.timeline_memory.lock().unwrap().get(&page,&engine.permission),Some(before));
    }
    #[test]
    fn fit_caption_span_tool_matches_manual_edit_and_returns_actionable_overlap_feedback() {
        let (_fixture,mut engine)=Fixture::configured_engine(Default::default(),|p|{
            p.assets[0].kind=AssetKind::Image;
            let mut next=p.tracks[0].clips[0].clone();next.id="next-image".into();next.timeline_start_ticks=2_800_000;next.duration_ticks=3_200_000;
            p.tracks[0].clips[0].timeline_start_ticks=2_400_000;p.tracks[0].clips[0].duration_ticks=200_000;p.tracks[0].clips.push(next);
        });
        let before=engine.base.clone();let id=before.tracks[0].clips[0].id.clone();
        let args=serde_json::json!({"clip":id,"transcript":"t","first":"approved","adjust_neighbors":false});
        let failed=engine.dispatch(call("fit_media_to_captions",args.clone()),&AtomicBool::new(false)).unwrap();
        assert_eq!(failed["executed"],false);assert!(failed["tool_error"].as_str().unwrap().contains("Adjust neighboring edges"));
        assert!(engine.calls.is_empty());assert_eq!(engine.candidate,before);
        let mut args=args;args["adjust_neighbors"]=serde_json::json!(true);
        let result=engine.dispatch(call("fit_media_to_captions",args),&AtomicBool::new(false)).unwrap();
        assert_eq!(result["validated_in_sandbox"],true);assert_eq!(engine.calls.len(),1);
        let mut manual=before.clone();manual.apply_edit(EditOperation::FitMediaToCaptions {clip_id:id,transcript_id:"t".into(),first_segment_id:"approved".into(),last_segment_id:None,adjust_neighbors:true}).unwrap();
        assert_eq!(engine.candidate,manual);assert_eq!(engine.base,before);
        assert_eq!(manual.tracks[0].clips[0].timeline_start_ticks,2_000_000);
        assert_eq!(manual.tracks[0].clips[0].duration_ticks,1_000_000);
        assert_eq!(manual.tracks[0].clips[1].timeline_start_ticks,3_000_000);
        assert!(result["changed_clip_timing"]["items"].as_array().unwrap().len()>=2);
    }
    #[test]
    fn ai_chat_first_image_covers_two_captions_with_one_validated_trim() {
        let (_fixture,mut engine)=Fixture::configured_engine(kelios_ai_contract::ReadPermission {project_transcripts:true,transcript:None},|base| {
            // This is an imported-image project with independent generated
            // narration, not an original capture with synchronized sidecars.
            base.recording_source_asset_id=None;
            base.tracks.retain(|track|matches!(track.kind,TrackKind::Screen|TrackKind::Microphone));
            base.tracks[1].kind=TrackKind::Audio;
            let asset=base.tracks[0].clips[0].asset_id.clone();
            base.assets.iter_mut().find(|a|a.id==asset).unwrap().kind=AssetKind::Image;
            let first=&mut base.tracks[0].clips[0];
            first.duration_ticks=5_233_333;first.source_duration_ticks=Some(5_233_333);
            let mut second=first.clone();second.id="second-image".into();second.timeline_start_ticks=5_233_333;
            second.duration_ticks=6_040_000;second.source_duration_ticks=Some(6_040_000);
            base.tracks[0].clips.push(second);
            base.tracks[1].clips[0].duration_ticks=83_200_000;base.tracks[1].clips[0].source_duration_ticks=Some(83_200_000);
            let voice=base.tracks[1].clips[0].asset_id.clone();
            base.narration_guides.insert(voice,vec![kelios_project::StoryCue{text:"First guide.".into(),start_ticks:0,end_ticks:2_880_000},kelios_project::StoryCue{text:"Second guide.".into(),start_ticks:2_880_000,end_ticks:7_200_000}]);
            for asset in &mut base.assets {if asset.kind!=AssetKind::Image {asset.duration_ticks=83_200_000;}}
            base.duration_ticks=83_200_000;
            let captions=&mut base.transcripts[0];captions.source_track_id=None;captions.segments.truncate(2);
            for (segment,(start,end)) in captions.segments.iter_mut().zip([(0,2_880_000),(2_880_000,7_200_000)]) {
                segment.linked_media=false;segment.start_ticks=start;segment.end_ticks=end;
                segment.words[0].start_ticks=start;segment.words[0].end_ticks=end;
            }
            base.validate().unwrap();
        });
        let original=std::fs::read(&engine.store.manifest).unwrap();
        let cancel=AtomicBool::new(false);
        let captions=engine.dispatch(call("get_caption_segments",serde_json::json!({"offset":0,"limit":2})),&cancel).unwrap();
        assert_eq!(captions["items"][1]["end_ticks"],"7200000");
        let guides=engine.dispatch(call("get_narration_guides",serde_json::json!({"offset":0,"limit":5})),&cancel).unwrap();
        assert_eq!(guides["items"][1]["end_ticks"],captions["items"][1]["end_ticks"]);
        let target_end=guides["items"][1]["end_ticks"].as_str().unwrap().parse::<i64>().unwrap();
        let delta=engine.base.tracks[0].clips[0].duration_ticks as i64-target_end;
        let receipt=engine.dispatch(call("adjust_clip_edge",serde_json::json!({"clip":"clip-screen","edge":"end","delta_ticks":delta})),&cancel).unwrap();
        assert_eq!(receipt["validated_in_sandbox"],true);
        assert_eq!(receipt["changed_clip_timing"]["items"][0]["end_ticks"],"7200000");
        assert_eq!(receipt["changed_clip_timing"]["items"][1]["start_ticks"],"7200000");
        assert_eq!(receipt["changed_clip_timing"]["total"],2);
        assert_eq!(engine.candidate.duration_ticks,83_200_000);
        assert_eq!(engine.candidate.transcripts,engine.base.transcripts);
        assert_eq!(engine.candidate.tracks[1],engine.base.tracks[1]);
        assert_eq!(std::fs::read(&engine.store.manifest).unwrap(),original);
        let steps=editor_ai_steps_with_context(engine.calls.clone(),&engine.base,&engine.permission,&engine.creator.lock().unwrap()).unwrap();
        let (final_candidate,_)=compile_editor_steps(&engine.base,&steps,&engine.id,&engine.folder,|_|panic!("A timing edit must not generate an image"),&cancel).unwrap();
        assert_eq!(final_candidate,engine.candidate);
    }
    #[test]
    fn new_editing_tools_compile_together_using_aliases_and_native_validation() {
        let (_fixture,mut engine)=Fixture::engine(kelios_ai_contract::ReadPermission::default());
        let original=std::fs::read(&engine.store.manifest).unwrap();
        let cancel=AtomicBool::new(false);
        for (name,args) in [
            ("split_clip",serde_json::json!({"clip":"clip-screen","at":"3000000","right_alias":"right"})),
            ("set_transitions",serde_json::json!({"track":"track-screen","from_clip":"clip-screen","to_clip":"@right","kind":"blur","duration":"300000"})),
            ("set_clip_speed",serde_json::json!({"clip":"@right","speed_milli":2000})),
            ("set_timeline_pause",serde_json::json!({"id":"hold","at":"1000000","duration":"1000000"})),
            ("set_filter_preset",serde_json::json!({"scope":{"track":"track-screen","clip":"@right"},"preset":"warm"})),
            ("link_clips",serde_json::json!({"ids":["clip-screen","caption-segment:private1"]})),
            ("set_caption_highlight",serde_json::json!({"enabled":true,"color_rgb":16711680})),
        ] {engine.dispatch(call(name,args),&cancel).unwrap_or_else(|e|panic!("{name}: {e}"));}
        assert_eq!(engine.candidate.tracks[0].clips.len(),2);
        assert_eq!(engine.candidate.linked_clips.len(),1);
        assert_eq!(engine.candidate.pause_map().output_duration_ticks,5_500_000);
        assert_eq!(engine.candidate.tracks[0].clips[0].transition_out.unwrap().kind,kelios_project::TransitionKind::Blur);
        assert_eq!(std::fs::read(&engine.store.manifest).unwrap(),original);
        engine.candidate.validate().unwrap();
        let previous=engine.candidate.clone();
        assert!(engine.dispatch(call("set_transitions",serde_json::json!({"track":"track-screen","from_clip":"@right","to_clip":"clip-screen","kind":"fade","duration":"300000"})),&cancel).is_err());
        assert_eq!(engine.candidate,previous,"a rejected addition cannot replace the valid candidate");
    }

    #[test]
    fn workflows_are_returned_for_user_review_without_execution_or_project_mutation() {
        let (_fixture,mut engine)=Fixture::engine(kelios_ai_contract::ReadPermission::default());
        let original=engine.base.clone();
        let cancel=AtomicBool::new(false);
        let actions = ["voiceover","generate_captions","export_video","import_media","undo","rename_project"];
        for action in actions {
            let result=engine.dispatch(call("open_editor_workflow",serde_json::json!({"action":action})),&cancel).unwrap();
            assert_eq!(result["started"],false);assert_eq!(result["requires_user_click"],true);
        }
        assert_eq!(engine.workflows.len(),actions.len());
        // Word sync runs through the native approval/recognition handler, not
        // the deferred user-click workflow queue. Direct dispatch must reject it.
        let error=engine.dispatch(call("open_editor_workflow",serde_json::json!({"action":"sync_caption_words"})),&cancel).unwrap_err();
        assert_eq!(error,"Word sync requires native approval and measured recognition evidence.");
        assert_eq!(engine.workflows.len(),actions.len());
        assert!(engine.calls.is_empty());assert_eq!(engine.candidate,original);
        assert_eq!(serde_json::from_slice::<ProjectManifest>(&std::fs::read(&engine.store.manifest).unwrap()).unwrap(),original);
        assert!(engine.dispatch(call("open_editor_workflow",serde_json::json!({"action":"export_audio","clip":"clip-screen"})),&cancel).is_err());
    }

    #[test]
    fn blur_proposals_render_once_and_preserve_editable_native_region_settings() {
        let (_fixture,mut engine)=Fixture::engine(kelios_ai_contract::ReadPermission::default());
        let cancel=AtomicBool::new(false);
        engine.dispatch(call("add_shape",serde_json::json!({"kind":"blur","at":"0","alias":"blur"})),&cancel).unwrap();
        engine.dispatch(call("set_blur_region",serde_json::json!({"clip":"@blur","x_milli":100,"y_milli":0,"width_milli":300,"height_milli":400,"strength_percent":90})),&cancel).unwrap();
        let clip=engine.candidate.tracks.iter().flat_map(|t|&t.clips).find(|c|c.visual.region_blur.is_some()).unwrap();
        assert_eq!(clip.visual.region_blur.unwrap().strength_percent,90);
        assert_eq!(clip.visual.region_blur.unwrap().height_milli,400);
        assert_eq!(engine.render_cache.borrow().len(),1);
    }

    #[test]
    fn designed_text_preserves_unspecified_typography_and_clip_timing() {
        let (_fixture,mut engine)=Fixture::engine(kelios_ai_contract::ReadPermission::default());
        let cancel=AtomicBool::new(false);
        engine.dispatch(call("set_element_design",serde_json::json!({"alias":"title","at":"0","kind":"text","text":"Hello\nWorld","color_rgb":16711680,"font_size":64,"italic":true})),&cancel).unwrap();
        let first=engine.candidate.tracks.iter().flat_map(|t|&t.clips).find(|c|engine.candidate.element_designs.contains_key(&c.asset_id)).unwrap().clone();
        engine.dispatch(call("set_element_design",serde_json::json!({"clip":"@title","alias":"updated","at":"0","weight":"800"})),&cancel).unwrap();
        let second=engine.candidate.tracks.iter().flat_map(|t|&t.clips).find(|c|c.id==first.id).unwrap();
        let design=&engine.candidate.element_designs[&second.asset_id];
        assert_eq!(design.text.as_deref(),Some("Hello\nWorld"));
        assert_eq!(design.text_style.color_rgb,16711680);assert!(design.text_style.italic);
        assert_eq!(design.text_style.font_size,64);assert_eq!(design.text_style.weight,800);
        assert_eq!((second.timeline_start_ticks,second.duration_ticks),(first.timeline_start_ticks,first.duration_ticks));
        engine.candidate.validate().unwrap();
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
        let (_fixture, mut engine) = Fixture::engine(kelios_ai_contract::ReadPermission { project_transcripts:false,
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
