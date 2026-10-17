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

#[tauri::command]
async fn run_ai_editor_request(
    request_id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<AiEditResult> {
    editor_ai_request::run_ai_editor_request(request_id, app, window).await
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
