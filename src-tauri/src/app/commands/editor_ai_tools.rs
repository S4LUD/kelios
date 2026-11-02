#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct EditorAiToolCall {
    name: String,
    arguments: serde_json::Value,
}

struct EditorAiTranscriptConsent {
    revision: EditorRevision,
    transcript: String,
    start: u64,
    end: u64,
}

fn editor_ai_steps(
    calls: Vec<EditorAiToolCall>,
    project: &ProjectManifest,
    permission: &kelios_ai_contract::ReadPermission,
) -> Result<Vec<EditorBatchStep>, String> {
    editor_ai_steps_with_context(calls,project,permission,&Default::default())
}

fn editor_ai_steps_with_context(
    calls:Vec<EditorAiToolCall>,
    project:&ProjectManifest,
    permission:&kelios_ai_contract::ReadPermission,
    creator:&editor_ai_creator::CreatorContext,
) -> Result<Vec<EditorBatchStep>,String> {
    if calls.is_empty()
        || calls.len() > 32
        || serde_json::to_vec(
            &calls
                .iter()
                .map(|c| (&c.name, &c.arguments))
                .collect::<Vec<_>>(),
        )
        .map_err(|_| "invalid calls")?
        .len()
            > 512 * 1024
    {
        return Err("tool batch exceeds limits".into());
    }
    calls
        .into_iter()
        .map(|call| {
            let validated = kelios_ai_contract::validate_call(&call.name, call.arguments)?;
            if let kelios_ai_contract::ValidatedCall::OpenWorkflow(args)=&validated {
                if args.action=="sync_caption_words" {
                    let key=serde_json::to_string(args).map_err(|_|"Invalid word-sync request")?;
                    let (track,words)=creator.caption_syncs.get(&key).ok_or("Word sync requires native approval and measured recognition evidence.")?;
                    return Ok(EditorBatchStep::CaptionWordSync {track:track.clone(),words:words.clone()});
                }
            }
            if let kelios_ai_contract::ValidatedCall::StyleApply(args)=&validated {
                let preset=creator.applied_presets.get(&args.id.0).or_else(||creator.presets.get(&args.id.0)).ok_or("Read the saved style presets before applying one.")?.clone();
                preset.validate()?;
                return Ok(EditorBatchStep::StylePreset {preset});
            }
            if let kelios_ai_contract::ValidatedCall::CleanupRemove(args)=&validated {
                let candidates=creator.candidates.values().cloned().collect::<Vec<_>>();
                let selected=args.candidates.iter().map(|id|id.0.clone()).collect::<Vec<_>>();
                let operations=kelios_project::cleanup_edits(&candidates,&selected)?;
                let ranges=operations.into_iter().map(|operation|match operation {
                    EditOperation::DeleteRange {start_ticks,end_ticks}=>Ok((start_ticks,end_ticks)),
                    _=>Err("Unsupported cleanup operation.")
                }).collect::<Result<Vec<_>,_>>()?;
                return Ok(EditorBatchStep::RemoveBaseRanges {ranges});
            }
            if let kelios_ai_contract::ValidatedCall::RemoveWords(args) = &validated {
                let transcript=project.transcripts.iter().find(|t|t.id==args.transcript.0).ok_or("transcript unavailable")?;
                let (start,end)=if permission.project_transcripts {(0,project.duration_ticks)}else {
                    let Some((id,start,end))=&permission.transcript else {return Err("transcript removal requires native context permission".into());};
                    if id!=&transcript.id {return Err("transcript permission mismatch".into());}
                    (*start,*end)
                };
                if transcript.source_track_id.is_none() {
                    return Err("manual captions are not linked media; use remove_caption".into());
                }
                for word in &args.words {
                    if !transcript
                        .segments
                        .iter()
                        .flat_map(|s| &s.words)
                        .any(|w| w.id == word.0 && w.start_ticks >= start && w.end_ticks <= end)
                    {
                        return Err("word removal exceeds consent".into());
                    }
                }
            }
            Ok(match kelios_ai_contract::instruction(validated)? {
                kelios_ai_contract::Instruction::CaptionMediaAlignment(settings)=>EditorBatchStep::CaptionMediaAlignment {settings},
                kelios_ai_contract::Instruction::Creator(_)=>return Err("This action requires its native assistant context and permission handler.".into()),
                kelios_ai_contract::Instruction::DesignedElement(settings)=>EditorBatchStep::DesignedElement {settings},
                kelios_ai_contract::Instruction::Edit(operation) => {
                    EditorBatchStep::Edit { operation }
                }
                kelios_ai_contract::Instruction::Split { clip, at, alias } => {
                    EditorBatchStep::Split {
                        clip,
                        timeline_ticks: at,
                        right_alias: alias,
                    }
                }
                kelios_ai_contract::Instruction::Text {
                    text,
                    at,
                    alias,
                    replace_clip,
                } => EditorBatchStep::Text {
                    text,
                    timeline_ticks: at,
                    alias,
                    replace_clip,
                },
                kelios_ai_contract::Instruction::Shape { kind, at, alias } => {
                    EditorBatchStep::Shape {
                        shape_kind: kind,
                        timeline_ticks: at,
                        alias,
                    }
                }
                kelios_ai_contract::Instruction::RemoveRanges(ranges) => {
                    EditorBatchStep::RemoveBaseRanges { ranges }
                }
            })
        })
        .collect()
}

fn editor_ai_permission(
    state: &AppState,
    revision: &EditorRevision,
) -> kelios_ai_contract::ReadPermission {
    let permission = state.23.lock().unwrap();
    kelios_ai_contract::ReadPermission { project_transcripts:false,
        transcript: permission
            .as_ref()
            .filter(|p| &p.revision == revision)
            .map(|p| (p.transcript.clone(), p.start, p.end)),
    }
}

#[tauri::command]
async fn set_editor_ai_transcript_consent(
    transcript: Option<String>,
    start: String,
    end: String,
    expected_revision: EditorRevision,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted editor window required");
    }
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        set_editor_ai_transcript_consent_blocking(transcript, start, end, expected_revision, state)
    })
    .await
    {
        Ok(result) => result,
        Err(_) => OpResult::err("could not update transcript permission"),
    }
}

fn set_editor_ai_transcript_consent_blocking(
    transcript: Option<String>,
    start: String,
    end: String,
    expected_revision: EditorRevision,
    state: State<AppState>,
) -> OpResult<()> {
    let _mutation = state.20.lock().unwrap();
    if !state.18.lock().unwrap().editor_active || recording_blocks_editor_actions(&state) {
        return OpResult::err(
            "transcript permission requires the active editor with recording stopped",
        );
    }
    let Some(current) = state.10.lock().unwrap().clone() else {
        return OpResult::err("no project open");
    };
    if let Err(error) = expected_revision.require_current(&current.edit_revision) {
        return OpResult::err(error);
    }
    let Some(transcript) = transcript else {
        *state.23.lock().unwrap() = None;
        invalidate_editor_proposals(&state);
        return OpResult::ok(());
    };
    let range = (
        kelios_ai_contract::Ticks(start).value(),
        kelios_ai_contract::Ticks(end).value(),
    );
    match range {
        (Ok(start), Ok(end))
            if start < end
                && end <= current.project.duration_ticks
                && current
                    .project
                    .transcripts
                    .iter()
                    .any(|t| t.id == transcript) =>
        {
            invalidate_editor_proposals(&state);
            *state.23.lock().unwrap() = Some(EditorAiTranscriptConsent {
                revision: expected_revision,
                transcript,
                start,
                end,
            });
            OpResult::ok(())
        }
        _ => OpResult::err("invalid transcript consent range"),
    }
}

#[tauri::command]
fn get_editor_ai_capabilities(window: tauri::WebviewWindow) -> OpResult<serde_json::Value> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted editor window required");
    }
    OpResult::ok(
        serde_json::json!({
            "version":kelios_ai_contract::CAPABILITY_VERSION,
            "tools":kelios_ai_contract::capabilities(),
            "blocked":kelios_ai_contract::BLOCKED,
            "transcript_permission_required":false,
            "context_access":"current_project",
            "permission_mode":"assistant_approval"
        }),
    )
}

#[tauri::command]
async fn read_editor_ai_context(
    name: String,
    arguments: serde_json::Value,
    expected_revision: EditorRevision,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<serde_json::Value> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted editor window required");
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let (mut snapshot, permission, output_path) = {
            let _mutation = state.20.lock().unwrap();
            if !state.18.lock().unwrap().editor_active {
                return Err("editor is not active".into());
            }
            let current = state.10.lock().unwrap().clone().ok_or("no project open")?;
            expected_revision.require_current(&current.edit_revision)?;
            let permission = editor_ai_permission(&state, &current.edit_revision);
            (current.project, permission, current.output_path)
        };
        let call = kelios_ai_contract::validate_call(&name, arguments)?;
        if let kelios_ai_contract::ValidatedCall::Drawings(args) = &call {
            if snapshot.drawing_document(&args.asset.0).is_none() {
                let asset = snapshot
                    .assets
                    .iter()
                    .find(|a| a.id == args.asset.0 && a.kind == AssetKind::Annotations)
                    .ok_or("annotation asset unavailable")?;
                let output = PathBuf::from(output_path);
                let root = editor_asset_root(&output);
                let path = editor_scoped_path(root, &asset.relative_path, false)?;
                let bytes = editor_read_bounded(&path, 4 * 1024 * 1024)?;
                let document: kelios_project::AnnotationDocument =
                    serde_json::from_slice(&bytes).map_err(|_| "invalid drawing sidecar")?;
                snapshot
                    .apply_edit(EditOperation::SetDrawingDocument {
                        asset_id: args.asset.0.clone(),
                        document,
                    })
                    .map_err(|_| "drawing sidecar exceeds supported editing bounds")?;
            }
        }
        kelios_ai_contract::read(&snapshot, call, &permission)
    })
    .await;
    match result {
        Ok(Ok(value)) => OpResult::ok(value),
        Ok(Err(error)) => OpResult::err(error),
        Err(_) => OpResult::err("context read failed"),
    }
}

#[tauri::command]
async fn prepare_editor_ai_tools(
    request_id: String,
    calls: Vec<EditorAiToolCall>,
    expected_revision: EditorRevision,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<EditorProposalPreview> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted editor window required");
    }
    let worker = app.clone();
    let validation_revision = expected_revision.clone();
    let validation_request_id=request_id.clone();
    let steps = tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = worker.state();
        let _mutation = state.20.lock().unwrap();
        if !state.18.lock().unwrap().editor_active || recording_blocks_editor_actions(&state) {
            return Err(
                "tool preparation requires the active editor with recording stopped".into(),
            );
        }
        let Some(current) = state.10.lock().unwrap().clone() else {
            return Err("no project open".into());
        };
        validation_revision.require_current(&current.edit_revision)?;
        let mut permission=editor_ai_permission(&state,&current.edit_revision);
        if state.25.lock().unwrap().get(&validation_request_id).is_some_and(|request|request.started&&request.revision==current.edit_revision&&!request.cancel.load(Ordering::Acquire)) {
            permission.project_transcripts=true;
        }
        let creator=state.25.lock().unwrap().get(&validation_request_id).map(|request|request.creator.clone());
        if let Some(creator)=creator {
            editor_ai_steps_with_context(calls,&current.project,&permission,&creator.lock().unwrap())
        }else{
            editor_ai_steps(calls,&current.project,&permission)
        }
    })
    .await;
    match steps {
        Ok(Ok(steps)) => {
            prepare_editor_proposal(request_id, steps, expected_revision, app, window).await
        }
        Ok(Err(error)) => OpResult::err(error),
        Err(_) => OpResult::err("tool validation failed; no edits were applied"),
    }
}

#[cfg(test)]
mod editor_ai_tool_tests {
    use super::*;
    fn tool(name: &str, arguments: serde_json::Value) -> EditorAiToolCall {
        EditorAiToolCall {
            name: name.into(),
            arguments,
        }
    }
    #[test]
    fn batch_limits_and_transcript_word_removal_fail_closed() {
        let mut project = ProjectManifest::new("permission", 5.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project
            .apply_edit(EditOperation::AddCaption {
                start_ticks: 0,
                end_ticks: 1_000_000,
                text: "private".into(),
            })
            .unwrap();
        let transcript = &project.transcripts[0];
        let id = transcript.id.clone();
        let word = transcript.segments[0].words[0].id.clone();
        let calls = vec![tool(
            "remove_transcript_words",
            serde_json::json!({"transcript":id,"words":[word]}),
        )];
        let denied = kelios_ai_contract::ReadPermission::default();
        assert!(editor_ai_steps(calls.clone(), &project, &denied).is_err());
        let permission = kelios_ai_contract::ReadPermission { project_transcripts:false,
            transcript: Some((id.clone(), 0, 1_000_000)),
        };
        // A manual caption must not be mistaken for permission to cut linked recording media.
        assert!(editor_ai_steps(calls.clone(), &project, &permission).is_err());
        project.transcripts[0].source_track_id = Some("track-screen".into());
        assert!(editor_ai_steps(calls.clone(), &project, &permission).is_ok());
        let narrow = kelios_ai_contract::ReadPermission { project_transcripts:false,
            transcript: Some((id, 1, 1_000_000)),
        };
        assert!(editor_ai_steps(calls, &project, &narrow).is_err());
        assert!(editor_ai_steps(vec![], &project, &denied).is_err());
        assert!(editor_ai_steps(
            vec![tool("reset_video_adjustments", serde_json::json!({})); 33],
            &project,
            &denied
        )
        .is_err());
        assert!(editor_ai_steps(
            vec![tool(
                "set_text",
                serde_json::json!({"text":"x".repeat(513*1024)})
            )],
            &project,
            &denied
        )
        .is_err());
    }

    #[test]
    fn shape_and_split_aliases_use_native_compiler_and_invalid_steps_never_mutate_base() {
        let mut project = ProjectManifest::new("aliases", 5.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        let base = project.clone();
        let calls = vec![
            tool(
                "split_clip",
                serde_json::json!({"clip":"clip-screen","at":"2000000","right_alias":"right"}),
            ),
            tool(
                "trim_end",
                serde_json::json!({"clip":"@right","removed":"1000000"}),
            ),
            tool(
                "add_shape",
                serde_json::json!({"kind":"arrow","at":"0","alias":"shape"}),
            ),
            tool(
                "patch_element",
                serde_json::json!({"clip":"@shape","opacity_milli":800}),
            ),
        ];
        let steps = editor_ai_steps(
            calls,
            &project,
            &kelios_ai_contract::ReadPermission::default(),
        )
        .unwrap();
        let rendered_svg = std::cell::RefCell::new(String::new());
        let (candidate, assets) = compile_editor_steps(
            &project,
            &steps,
            "aliases",
            "generated",
            |svg| {
                *rendered_svg.borrow_mut() = svg.to_owned();
                Ok(vec![1, 2])
            },
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(rendered_svg.borrow().contains("<svg"));
        assert_eq!(candidate.tracks[0].clips.len(), 2);
        assert_eq!(candidate.tracks[0].clips[1].duration_ticks, 2_000_000);
        assert_eq!(assets.len(), 1);
        assert_eq!(project, base);
        let bad = editor_ai_steps(
            vec![tool(
                "patch_element",
                serde_json::json!({"clip":"@missing","opacity_milli":800}),
            )],
            &project,
            &kelios_ai_contract::ReadPermission::default(),
        )
        .unwrap();
        assert!(compile_editor_steps(
            &project,
            &bad,
            "bad",
            "generated",
            |_| Ok(vec![]),
            &AtomicBool::new(false)
        )
        .is_err());
        assert_eq!(project, base);
    }
    #[test]
    fn validated_tools_feed_existing_simulator_without_applying_or_file_access() {
        let mut project = ProjectManifest::new("tools", 5.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        let calls = vec![
            EditorAiToolCall {
                name: "set_video_adjustment".into(),
                arguments: serde_json::json!({"property":"brightness","value":15}),
            },
            EditorAiToolCall {
                name: "set_text".into(),
                arguments: serde_json::json!({"text":"Title","at":"0","alias":"title","replace_clip":null}),
            },
            EditorAiToolCall {
                name: "patch_element".into(),
                arguments: serde_json::json!({"clip":"@title","opacity_milli":800}),
            },
        ];
        let steps = editor_ai_steps(
            calls,
            &project,
            &kelios_ai_contract::ReadPermission::default(),
        )
        .unwrap();
        let (candidate, assets) = compile_editor_steps(
            &project,
            &steps,
            "test",
            "generated",
            |_| Ok(vec![1, 2]),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(candidate.video_adjustments.brightness, 15);
        assert_eq!(project.video_adjustments.brightness, 0);
        assert_eq!(
            candidate
                .tracks
                .iter()
                .find(|t| t.kind == TrackKind::Stickers)
                .unwrap()
                .clips[0]
                .visual
                .opacity_milli,
            800
        );
        assert_eq!(assets.len(), 1);
        assert!(editor_ai_steps(
            vec![EditorAiToolCall {
                name: "apply_editor_proposal".into(),
                arguments: serde_json::json!({})
            }],
            &project,
            &kelios_ai_contract::ReadPermission::default()
        )
        .is_err());
    }
}
