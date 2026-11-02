use super::setup::{Status, call};
use super::*;
use lucide_dioxus::{Check, ChevronRight, Copy, ShieldAlert};

#[path = "ai_chat/lifecycle.rs"]
mod lifecycle;
#[path = "ai_chat/models.rs"]
mod models;
#[path = "ai_chat/state.rs"]
mod state;
#[path = "ai_chat/submission.rs"]
mod submission;
#[path = "ai_chat/history.rs"]
mod history;
#[path = "ai_chat/mentions.rs"]
mod mentions;
pub(super) use history::HistoryActions;

use self::models::*;
use lifecycle::{use_chat_connection, use_chat_stream};
use state::ChatSignals;
use submission::use_chat_submission;

#[component]
fn CopyChatMessage(text: String) -> Element {
    let mut copying = use_signal(|| false);
    let mut outcome = use_signal(|| 0u8);
    let label = match outcome() {1 => "Copied", 2 => "Could not copy. Try again", _ => "Copy message"};
    rsx! {div {class:"editor-ai-message-actions",
        button {class:"editor-ai-copy-message",r#type:"button",title:label,aria_label:label,disabled:copying(),onclick:move |_| {
            let text=text.clone();
            async move {
                if copying() {return;}
                copying.set(true);
                let script=format!("try {{ await navigator.clipboard.writeText({}); dioxus.send(true); }} catch (_) {{ dioxus.send(false); }}",serde_json::to_string(&text).unwrap_or_default());
                let copied=document::eval(&script).recv::<bool>().await.unwrap_or(false);
                outcome.set(if copied {1}else{2});
                copying.set(false);
            }
        },if outcome()==1 {Check {size:14}}else{Copy {size:14}}}
    }}
}

#[component]
fn AssistantRounds(rounds:Vec<ResponseRound>,text:String,thinking:String,tools:Vec<ToolActivity>,prefix:usize,
    #[props(default)] active:bool,#[props(default)] paused:bool,#[props(default)] tool:Option<String>,#[props(default)] open_rounds:Vec<u32>,
    #[props(default)] on_open_change:Option<EventHandler<(u32,bool)>>)->Element {
    let rounds=response_groups(if rounds.is_empty(){vec![ResponseRound{id:0,text,thinking,tool_activity:tools}]}else{rounds});
    let last=rounds.last().map(|round|round.id);
    rsx! {for round in rounds {
        div {key:"{round.id}",class:"editor-ai-round","data-round-id":"{round.id}",
            if ((active||paused)&&Some(round.id)==last&&(round.text.trim().is_empty()||tool.is_some()))||distinct_thinking(&round.text,&round.thinking)||!round.tool_activity.is_empty() {
                ThinkingDetails {index:8192+prefix*8+round.id as usize,
                    content:if distinct_thinking(&round.text,&round.thinking){round.thinking.clone()}else{String::new()},tools:round.tool_activity,
                    active:active&&Some(round.id)==last&&(round.text.trim().is_empty()||tool.is_some()),
                    paused:paused&&Some(round.id)==last,
                    tool:if Some(round.id)==last {tool.clone()}else{None},
                    initially_open:open_rounds.contains(&round.id),on_open_change:move|open|{if let Some(callback)=on_open_change {callback.call((round.id,open));}}}
            }
            if !round.text.trim().is_empty(){div {class:"editor-ai-round-response",MarkdownReply {source:round.text.clone(),index:prefix*16+round.id as usize}CopyChatMessage {text:round.text}}}
        }
    }}
}

#[component]
fn ThinkingDetails(content:String,index:usize,#[props(default)] tools:Vec<ToolActivity>,#[props(default)] active:bool,#[props(default)] paused:bool,#[props(default)] tool:Option<String>,#[props(default)] initially_open:bool,#[props(default)] on_open_change:Option<EventHandler<bool>>)->Element {
    let mut expanded=use_signal(move||initially_open);
    let has_thoughts=!content.trim().is_empty()||!tools.is_empty();
    let (label,accessible,busy)=activity_status(&content,&tools,active,paused,tool.as_deref());
    rsx! {details {class:"editor-ai-thinking",open:expanded(),
        summary {aria_disabled:!has_thoughts,onclick:move |event|{
            event.prevent_default();if !has_thoughts {return;}
            let next=!expanded();expanded.set(next);
            if let Some(on_open_change)=on_open_change {on_open_change.call(next);}
        },
            ThinkingStatus {label,accessible,busy,announce:active||paused}
            if has_thoughts {ChevronRight {class:"editor-ai-thinking-chevron",size:14,stroke_width:2}}
        }
        if has_thoughts {div {class:"editor-ai-activity",
            for (part_index,part) in activity_parts(&content,&tools).into_iter().enumerate() {
                match part {
                    ActivityPart::Thought(text)=>rsx!{MarkdownReply {key:"thought-{part_index}",source:text,index:index*128+part_index}},
                    ActivityPart::Tool(entry)=>{
                        let state=if entry.finished {"Ran"}else if paused&&tool.as_deref()==Some(entry.name.as_str()) {"Waiting"}else if active&&tool.as_deref()==Some(entry.name.as_str()) {"Running"}else{"Stopped"};
                        let label=format!("{state} {}",entry.name.replace('_'," "));
                        rsx!{div {key:"tool-{part_index}",class:"editor-ai-tool-activity",title:entry.name,
                            if entry.finished {Check {size:13,stroke_width:2}}else{Circle {size:13,stroke_width:2}}
                            span {"{label}"}
                        }}
                    }
                }
            }
        }}
    }}
}

#[component]
fn ThinkingStatus(label:String,accessible:String,busy:bool,announce:bool)->Element {
    rsx! {span {class:"editor-ai-thinking-status",role:if announce{Some("status")}else{None},aria_label:accessible,
        span {class:if busy{"editor-ai-thinking-shimmer"}else{"editor-ai-activity-label"},"data-label":"{label}",aria_hidden:"true","{label}"}
        if busy {span {class:"editor-ai-thinking-dots",aria_hidden:"true",
            span {"."}span {"."}span {"."}
        }}
    }}
}

#[cfg(test)]
fn compact(value: &serde_json::Value) -> String {
    let text = value.to_string();
    if text.chars().count() > 120 {
        format!("{}…", text.chars().take(120).collect::<String>())
    } else {
        text
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn review_names_new_edits_without_exposing_internal_targets() {
        let targets=["/timeline_pauses/pause/duration_ticks","/linked_clips","/tracks/video/clips/a/transition_out","/clip_video_adjustments/a","/element_designs/a/text_style/weight","/caption_highlight/enabled","/output_canvas/framing/fit"];
        let review=Review {changes:targets.iter().map(|target|Change {target:(*target).into(),field:target.rsplit('/').next().unwrap().into(),before:serde_json::Value::Null,after:serde_json::json!(true)}).collect(),total:targets.len(),before_duration:"0".into(),after_duration:"0".into(),generated_assets:0,before_canvas:None,after_canvas:None,affected_tracks:vec![]};
        let summary=review_summary(&review,1_000_000).join(" ");
        for expected in ["pauses","links","transitions","filters","design","highlighting","layout"] {assert!(summary.contains(expected),"{expected}: {summary}");}
        assert!(!summary.contains("clip_video_adjustments")&&!summary.contains("/tracks"));
    }

    #[test]
    fn old_duplicate_and_other_request_stream_updates_are_ignored() {
        assert!(newer_stream_update("current",2,"current",3));
        assert!(!newer_stream_update("current",2,"current",2));
        assert!(!newer_stream_update("current",2,"current",1));
        assert!(!newer_stream_update("current",2,"previous",9));
        assert!(!newer_stream_update("",0,"",1));
    }
    #[test]
    fn failed_retries_are_removed_but_successful_repeated_turns_are_preserved() {
        let complete = vec![("user".into(),"hello".into(),Thoughts::default()),("assistant".into(),"Hi".into(),Thoughts::default()),
            ("user".into(),"hello".into(),Thoughts::default()),("assistant".into(),"Hi again".into(),Thoughts::default())];
        let mut messages = complete.clone();
        messages.extend([(String::from("user"),String::from("failed"),Thoughts::default()),(String::from("user"),String::from("failed"),Thoughts::default())]);
        prune_unanswered_turns(&mut messages);
        assert_eq!(messages, complete);
        let mut only_failed = vec![(String::from("user"),String::from("failed"),Thoughts::default())];
        prune_unanswered_turns(&mut only_failed);
        assert!(only_failed.is_empty());
    }
    #[test]
    fn comparison_apply_and_undo_keep_the_same_surviving_source_frame() {
        let mut before = ProjectManifest::new("remap", 8.0, 30);
        before.add_recording_track(TrackKind::Screen, "screen.mp4");
        let mut after = before.clone();
        after
            .apply_edit(EditOperation::DeleteRange {
                start_ticks: 0,
                end_ticks: 2_000_000,
            })
            .unwrap();
        after
            .apply_edit(EditOperation::SetTrackSpeed {
                track_id: "track-screen".into(),
                speed_milli: 2000,
            })
            .unwrap();
        assert_eq!(remap_time(&before, &after, 4.0), 1.0);
        assert_eq!(remap_time(&after, &before, 1.0), 4.0);
        assert_eq!(remap_time(&before, &after, 1.0), 0.0);
    }
    #[test]
    fn metadata_display_is_plain_bounded_text() {
        let text = compact(&serde_json::json!({"text":"<script>never execute</script>"}));
        assert!(text.contains("<script>"));
        assert!(
            compact(&serde_json::json!("x".repeat(1000)))
                .chars()
                .count()
                <= 121
        );
    }
}
#[component]
pub(super) fn AiEditorChat(
    active: bool,
    mut session: Signal<Option<EditorSessionInfo>>,
    mut comparison: Signal<Option<EditorSessionInfo>>,
    mut comparison_time: Signal<f64>,
    mut playing: Signal<bool>,
    mut playhead: Signal<f64>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
    selected_clip: Signal<String>,
) -> Element {
    let mut connection = use_signal(|| None::<Status>);
    let mut messages = use_signal(|| Vec::<(String, String, Thoughts)>::new());
    let mut pending_message = use_signal(String::new);
    let mentioned_items=use_signal(Vec::<TimelineMention>::new);
    let mut pending_mentions=use_signal(Vec::<TimelineMention>::new);
    let history_start = use_signal(|| 0usize);
    let history_ready = use_signal(||false);
    let history_user_id = use_signal(String::new);
    let history_assistant_id = use_signal(String::new);
    let model_profile = use_signal(String::new);
    let mut switching_model = use_signal(|| false);
    let connection_epoch = use_signal(|| 0u64);
    let history_project = use_signal(|| {
        session
            .peek()
            .as_ref()
            .map(|s| s.output_path.clone())
            .unwrap_or_default()
    });
    let instruction = use_signal(String::new);
    let fallback_asset=use_signal(||None::<String>);
    let visual_asset=try_consume_context::<ai_visual_context::VisualFocus>().map_or(fallback_asset,|focus|focus.asset);
    let mut visual_approval=use_signal(||None::<VisualApproval>);
    let mut visual_reply_busy=use_signal(||false);
    let mut input_evaluator = use_signal(|| None::<document::Eval>);
    use_effect(move || {
        let _text = instruction.read().clone();
        let current = *input_evaluator.peek();
        let current = current.unwrap_or_else(|| {
            let evaluator = document::eval(include_str!("../../../../assets/editor-chat-input.js"));
            input_evaluator.set(Some(evaluator));
            evaluator
        });
        let _ = current.send(serde_json::json!({"sync":true}));
    });
    use_drop(move || {
        if let Some(evaluator) = *input_evaluator.peek() {
            let _ = evaluator.send(serde_json::json!({"stop":true}));
        }
    });
    let mut running = use_signal(|| false);
    let mut streaming_text = use_signal(String::new);
    let mut streaming_thinking = use_signal(String::new);
    let mut streaming_tools=use_signal(Vec::<ToolActivity>::new);
    let mut expanded_rounds=use_signal(Vec::<u32>::new);
    let mut streaming_rounds=use_signal(Vec::<ResponseRound>::new);
    let mut active_tool=use_signal(||None::<String>);
    let stream_ready = use_signal(|| false);
    let stream_error = use_signal(String::new);
    let stream_evaluator = use_signal(|| None::<document::Eval>);
    let stream_sequence = use_signal(|| 0u64);
    let stream_owner = use_signal(|| None::<EditorRevisionInfo>);
    let mut applying = use_signal(|| false);
    let mut phase = use_signal(|| "Ready".to_owned());
    let mut error = use_signal(String::new);
    let mut request_id = use_signal(String::new);
    let mut result = use_signal(|| None::<Plan>);
    let mut review = use_signal(|| None::<Review>);
    let mut applied_revision = use_signal(|| None::<EditorRevisionInfo>);
    let mut proposal_undone=use_signal(||false);
    let mut approval_mode = use_signal(|| "review_first".to_owned());
    let mut confirmed_approval_mode = use_signal(|| "review_first".to_owned());
    let mut approval_saving = use_signal(|| false);
    let mut failed_response = use_signal(|| None::<(String, Thoughts)>);
    let active_signal = use_signal(|| active);
    let mut scroll_evaluator=use_signal(||None::<document::Eval>);
    let mut previously_running=use_signal(||false);
    use_effect(move || {
        let active=active_signal();let current_running=running();
        let existing=*scroll_evaluator.peek();
        let evaluator=existing.unwrap_or_else(||{
            let evaluator=document::eval(include_str!("../../../../assets/editor-chat-scroll.js"));
            scroll_evaluator.set(Some(evaluator));evaluator
        });
        let _=evaluator.send(serde_json::json!({"active":active,"newTurn":current_running&&!*previously_running.peek()}));
        previously_running.set(current_running);
    });
    use_drop(move || {
        if let Some(evaluator)=*scroll_evaluator.peek() {
            let _=evaluator.send(serde_json::json!({"stop":true}));
        }
    });
    let mut owner_epoch = use_signal(|| 0u64);
    let state = ChatSignals {
        mentions:mentioned_items,pending_mentions,
        visual_asset,playhead,visual_approval,active_tool,expanded_rounds,streaming_rounds,
        session,
        comparison,
        selected_clip,
        connection,
        messages,
        pending_message,
        history_start,
        model_profile,
        switching_model,
        connection_epoch,
        history_project,
        history_ready,history_user_id,history_assistant_id,
        instruction,
        running,
        streaming_text,
        streaming_thinking,
        streaming_tools,
        stream_ready,
        stream_error,
        stream_evaluator,
        stream_sequence,
        stream_owner,
        applying,
        phase,
        error,
        request_id,
        result,
        review,
        applied_revision,
        proposal_undone,
        approval_mode,
        confirmed_approval_mode,
        approval_saving,
        failed_response,
        active_signal,
        owner_epoch,
    };
    let invalidate_request = use_callback(move |()| {
        visual_approval.set(None);
        pending_message.set(String::new());
        pending_mentions.set(Vec::new());
        streaming_text.set(String::new());
        streaming_thinking.set(String::new());
        streaming_tools.set(Vec::new());
        streaming_rounds.set(Vec::new());
        let epoch = owner_epoch.peek().wrapping_add(1);
        owner_epoch.set(epoch);
        let id = if applied_revision.peek().is_none() {
            let id = request_id.peek().clone();
            request_id.set(String::new());
            id
        } else {
            String::new()
        };
        comparison.set(None);
        if *running.peek() {
            running.set(false);
            phase.set("Canceled — permissions or instruction changed".into());
        }
        if applied_revision.peek().is_none() {
            result.set(None);
            review.set(None);
        }
        if !id.is_empty() {
            wasm_bindgen_futures::spawn_local(discard(id));
        }
    });
    use_chat_connection(active, state, invalidate_request);
    use_chat_stream(state);
    let (history_notice,has_earlier,load_earlier)=history::use_project_history(state);
    let apply_changes = use_callback(move |automatic: bool| {
        if applying() || (!automatic && running()) {
            return;
        }
        let Some(p) = result.peek().as_ref().and_then(|r| r.proposal.clone()) else {
            return;
        };
        applying.set(true);
        spawn(async move {
            let _queue = editor_commands::wait_for_editor_edits().await;
            comparison.set(None);
            if revision(session) != Some(p.revision.clone()) || !*active_signal.peek() {
                applying.set(false);
                error.set("Your video changed. Review an updated edit first.".into());
                return;
            }
            playing.set(false);
            match call::<Applied>("apply_editor_proposal",serde_json::json!({"proposalId":p.proposal_id,"approvalToken":p.approval_token,"automatic":automatic})).await {
                Ok(value) if session.peek().as_ref().is_some_and(|current|current.native_session_id()==value.session.native_session_id())=>{
                    let at=session.peek().as_ref().map_or(0.0,|s|remap_time(&s.project,&value.session.project,playhead()));
                    playhead.set(at);applied_revision.set(value.session.edit_revision.clone());session.set(Some(value.session));
                    can_undo.set(value.can_undo);can_redo.set(value.can_redo);
                    if !value.durable_receipt {error.set("Changes saved; recovery is pending. Do not apply again.".into());}
                },
                Ok(_)=>{},Err(e)=>error.set(e),
            }
            applying.set(false);
        });
    });
    let (send, retry) = use_chat_submission(state, apply_changes);
    let cancel = move |_| async move {
        if running() && !pending_message.peek().is_empty() {
            // Commit the visible turn before invalidating its stream owner.
            // Mark partial output so it is never reused as a completed answer.
            let stopped = "Response stopped.".to_owned();
            append_chat_message(messages,history_start,"user",pending_message.peek().clone());
            if let Some((_,_,thoughts))=messages.write().last_mut(){thoughts.failure=Some(stopped.clone());thoughts.history_id=history_user_id.peek().clone();thoughts.mentions=pending_mentions.peek().clone();}
            append_chat_message(messages,history_start,"assistant",streaming_text.peek().clone());
            if let Some((_,_,thoughts))=messages.write().last_mut(){
                *thoughts=Thoughts {history_id:history_assistant_id.peek().clone(),text:streaming_thinking.peek().clone(),tools:streaming_tools.peek().clone(),rounds:streaming_rounds.peek().clone(),open_rounds:expanded_rounds.peek().clone(),response_id:None,failure:Some(stopped),..Default::default()};
            }
        }
        visual_approval.set(None);
        active_tool.set(None);
        failed_response.set(None);
        error.set(String::new());
        pending_message.set(String::new());
        pending_mentions.set(Vec::new());
        streaming_text.set(String::new());
        streaming_thinking.set(String::new());
        streaming_tools.set(Vec::new());
        streaming_rounds.set(Vec::new());
        let epoch = owner_epoch.peek().wrapping_add(1);
        owner_epoch.set(epoch);
        comparison.set(None);
        let id = request_id.peek().clone();
        request_id.set(String::new());
        running.set(false);
        phase.set("Canceled — nothing applied".into());
        result.set(None);
        review.set(None);
        discard(id).await;
    };
    let compare = move |_| async move {
        if comparison.peek().is_some() {
            comparison.set(None);
            return;
        }
        let Some(p) = result.peek().as_ref().and_then(|r| r.proposal.clone()) else {
            return;
        };
        let epoch = *owner_epoch.peek();
        match call::<EditorSessionInfo>(
            "get_ai_proposal_preview",
            serde_json::json!({"proposalId":p.proposal_id}),
        )
        .await
        {
            Ok(candidate)
                if *owner_epoch.peek() == epoch
                    && result
                        .peek()
                        .as_ref()
                        .and_then(|r| r.proposal.as_ref())
                        .is_some_and(|current| current.proposal_id == p.proposal_id)
                    && revision(session) == Some(p.revision) =>
            {
                playing.set(false);
                comparison_time.set(session.peek().as_ref().map_or(0.0, |s| {
                    remap_time(&s.project, &candidate.project, playhead())
                }));
                comparison.set(Some(candidate));
            }
            Ok(_) => error.set("Proposal changed; regenerate first.".into()),
            Err(e) => error.set(e),
        }
    };
    let apply = move |_| apply_changes.call(false);
    let undo = move |_| async move {
        let Some(expected) = applied_revision.peek().clone() else {
            return;
        };
        let Some(p) = result.peek().as_ref().and_then(|r| r.proposal.clone()) else {
            return;
        };
        applying.set(true);
        let _queue = editor_commands::wait_for_editor_edits().await;
        comparison.set(None);
        playing.set(false);
        match call::<EditorSessionInfo>(
            "undo_ai_editor_proposal",
            serde_json::json!({"proposalId":p.proposal_id,"expectedRevision":expected}),
        )
        .await
        {
            Ok(value) => {
                let at = session
                    .peek()
                    .as_ref()
                    .map_or(0.0, |s| remap_time(&s.project, &value.project, playhead()));
                playhead.set(at);
                session.set(Some(value));
                applied_revision.set(None);
                proposal_undone.set(true);
                phase.set("Proposal undone. Use normal Redo if needed.".into());
                refresh_editor_history_state(can_undo, can_redo).await;
            }
            Err(e) => error.set(e),
        }
        applying.set(false);
    };
    let more = move |_| async move {
        let Some(p) = result.peek().as_ref().and_then(|r| r.proposal.clone()) else {
            return;
        };
        let offset = review.peek().as_ref().map_or(0, |r| r.changes.len());
        let epoch = *owner_epoch.peek();
        match call::<Review>(
            "get_ai_proposal_review",
            serde_json::json!({"proposalId":p.proposal_id,"offset":offset,"limit":20}),
        )
        .await
        {
            Ok(next)
                if *owner_epoch.peek() == epoch
                    && result
                        .peek()
                        .as_ref()
                        .and_then(|r| r.proposal.as_ref())
                        .is_some_and(|current| current.proposal_id == p.proposal_id) =>
            {
                if let Some(r) = review.write().as_mut() {
                    r.changes.extend(next.changes);
                }
            }
            Ok(_) => {}
            Err(e) => error.set(e),
        }
    };
    let ready = history_ready() && connection
        .read()
        .as_ref()
        .is_some_and(|s| s.has_key && !s.model.trim().is_empty() && s.active_profile.is_some());
    let current_revision = revision(session);
    let plan = result.read().clone();
    let r = review.read().clone();
    let p = plan.as_ref().and_then(|r| r.proposal.as_ref());
    let stale = p.is_some_and(|p| Some(&p.revision) != current_revision.as_ref());
    let base_time = session
        .read()
        .as_ref()
        .map_or(1_000_000, |s| s.project.timebase.ticks_per_second);
    let choose_approval = use_callback(move |mode: String| {
        if approval_saving() {
            return;
        }
        let old = confirmed_approval_mode.peek().clone();
        approval_saving.set(true);
        spawn(async move {
            match call::<String>("set_ai_edit_approval", serde_json::json!({"mode":mode})).await {
                Ok(saved) => {
                    approval_mode.set(saved.clone());
                    confirmed_approval_mode.set(saved);
                }
                Err(e) => {
                    if mode == "review_first" {
                        approval_mode.set(mode.clone());
                        confirmed_approval_mode.set(mode);
                    } else {
                        approval_mode.set(old);
                    }
                    error.set(e);
                }
            }
            approval_saving.set(false);
        });
    });
    let reply_visual=use_callback(move |allow:bool| {
        if visual_reply_busy(){return;}
        let Some(approval)=visual_approval.peek().clone() else{return;};
        let id=request_id.peek().clone();if id.is_empty()||!running(){return;}
        visual_reply_busy.set(true);
        spawn(async move {
            let response=call::<bool>("reply_ai_visual_approval",serde_json::json!({"requestId":id,"approvalId":approval.id,"allow":allow})).await;
            if request_id.peek().as_str()==id&&visual_approval.peek().as_ref().is_some_and(|p|p.id==approval.id) {
                match response {Ok(_)=>visual_approval.set(None),Err(e)=>error.set(e)}
            }
            visual_reply_busy.set(false);
        });
    });
    use_effect(move || {if !running(){visual_approval.set(None);}});
    let choose_model = move |_| {
        if running() || applying() || switching_model() {
            return;
        }
        invalidate_request.call(());
        switching_model.set(true);
        spawn(async move {
            match call::<Status>(
                "update_ai_profile_selection",
                serde_json::json!({"profileId":model_profile.peek().clone(),"remove":false}),
            )
            .await
            {
                Ok(s) => connection.set(Some(s)),
                Err(e) => error.set(e),
            }
            switching_model.set(false);
        });
    };
    let response_actions=rsx! {
        if let Some(plan)=&plan {
            ai_workflows::WorkflowButtons {key:"workflows-{plan.request_id}",workflows:plan.workflows.clone(),
                revision:applied_revision().or_else(||plan.workflow_revision.clone()),current:current_revision.clone(),
                disabled:running()||applying()||switching_model()||proposal_undone()||(plan.proposal.is_some()&&applied_revision().is_none())||editor_commands::editor_edits_pending()}
            if let Some(r)=&r {
                div {class:"editor-ai-review",role:"group",aria_label:"Edit changes",
                    div {class:"editor-ai-review-heading",
                        div {class:"editor-ai-review-copy",
                            strong {if proposal_undone(){"Changes undone"}else if applied_revision().is_some(){"Changes applied"}else{"Proposed changes"}}
                            if let Some(line)=review_summary(r,base_time).first(){p{class:"editor-ai-review-line","{line}"}}
                        }
                        if !proposal_undone() {
                            if applied_revision().is_none(){button{class:"editor-panel-collapse",title:"Discard changes",aria_label:"Discard proposed changes",disabled:applying(),onclick:cancel,X{size:16}}}
                            else{button {class:"editor-ai-undo-action",title:"Undo changes",aria_label:"Undo changes",onclick:undo,disabled:applying()||current_revision!=applied_revision(),Undo2{size:14,stroke_width:2},"Undo"}}
                        }
                    }
                    div {class:"editor-ai-review-actions",
                        if !proposal_undone() {
                            if applied_revision().is_none() {
                                button {class:"editor-ai-secondary",onclick:compare,disabled:stale||applying(),Play{size:14},if comparison.read().is_some(){"Original"}else{"Preview"}}
                                button {class:"editor-tool-import",onclick:apply,disabled:stale||applying()||running(),if applying(){"Applying…"}else{"Apply changes"}}
                            }
                        }
                        details {class:"editor-ai-review-details",
                        summary {span{"View changes"}ChevronRight {size:13,stroke_width:2}}
                        for line in review_summary(r,base_time){p{class:"editor-ai-review-line","{line}"}}
                        if r.changes.iter().any(|change|change.field=="speed_milli")&&r.affected_tracks.iter().any(|(kind,_)|matches!(kind.as_str(),"system_audio"|"microphone"|"audio")){small{class:"editor-ai-help","Audio timing updates with the video."}}
                        if r.changes.len()<r.total {button {class:"editor-ai-review-more",onclick:more,"See more changes"}}
                        }
                    }
                    if !proposal_undone()&&applied_revision().is_none() {
                        if stale {small{class:"editor-ai-help","Your video changed. Ask again for an updated edit."}}
                        if comparison.read().is_some() {
                            if let Some(candidate)=comparison.read().as_ref() {
                                SettingsSlider {value:comparison_time(),min:0.0,max:candidate.project.duration_seconds(),step:0.01,class:"editor-ai-compare-slider",aria_label:"Proposal preview time".to_owned(),disabled:false,oninput:move |v|comparison_time.set(v),oncommit:move |v|comparison_time.set(v)}
                            }
                        }
                    }
                }
            }
        }
    };
    rsx! {
        section {class:"editor-ai-chat",aria_label:"AI editing requests",
            div {class:"editor-ai-chat-thread",
            if has_earlier(){button {class:"editor-ai-history-earlier",onclick:move |_|load_earlier.call(()),"Load earlier messages"}}
            div {class:"editor-ai-messages",role:"log",aria_label:"Conversation",aria_live:"polite",
                for (index,(role,content,thinking)) in messages.read().iter().enumerate(){article {key:"{index}",class:if role=="user"{"editor-ai-message user"}else{"editor-ai-message assistant"},aria_label:if role=="user"{"Your message"}else{"Assistant message"},if role=="assistant"{
                    if thinking.failure.is_some(){small{"Incomplete response"}}
                    AssistantRounds {rounds:thinking.rounds.clone(),text:content.clone(),thinking:thinking.text.clone(),tools:thinking.tools.clone(),prefix:index+1,open_rounds:thinking.open_rounds.clone(),on_open_change:move|(id,open)|{
                        if let Some((_,_,thoughts))=messages.write().get_mut(index){remember_open_round(&mut thoughts.open_rounds,id,open);}
                    }}
                    if let Some(reason)=&thinking.failure{div{class:"editor-ai-history-failure",p{"I couldn’t complete this request."}p{class:"editor-ai-error-reason","{reason}"}}}
                    if plan.as_ref().is_some_and(|plan|thinking.response_id.as_deref()==Some(plan.request_id.as_str())) {{response_actions.clone()}}
                }else{div {class:"editor-ai-user-bubble",p {"{content}"}mentions::MentionChips{items:thinking.mentions.clone()}}CopyChatMessage {text:content.clone()}}}}
                if !pending_message.read().is_empty() {article {class:"editor-ai-message user",aria_label:"Your submitted message",
                    div {class:"editor-ai-user-bubble",
                        p {"{pending_message}"}
                        mentions::MentionChips{items:pending_mentions()}
                    }
                    CopyChatMessage {text:pending_message()}
                }}
                if (running() && visual_approval().is_none()) || !streaming_text.read().is_empty() || !streaming_thinking.read().is_empty() || !streaming_tools.read().is_empty() || !streaming_rounds.read().is_empty() {
                    article {class:"editor-ai-message assistant",aria_label:"Assistant response in progress",aria_busy:running(),
                        AssistantRounds {rounds:streaming_rounds(),text:streaming_text(),thinking:streaming_thinking(),tools:streaming_tools(),prefix:65536,
                            active:running()&&visual_approval().is_none(),paused:running()&&visual_approval().is_some(),tool:active_tool(),open_rounds:expanded_rounds(),on_open_change:move|(id,open)|{
                                let mut opened=expanded_rounds.write();
                                remember_open_round(&mut opened,id,open);
                            }}
                    }
                }
                if running() {if let Some(approval)=visual_approval() {
                    article {class:"editor-ai-message assistant",aria_label:"Assistant permission request",
                        small {"Permission request"}
                        p {"{approval.description}"}
                        div {class:"editor-ai-applied-actions",
                            button {class:"editor-ai-secondary",disabled:visual_reply_busy(),onclick:move |_|reply_visual.call(false),"Deny"}
                            button {class:"app-primary-action",disabled:visual_reply_busy(),onclick:move |_|reply_visual.call(true),"Allow"}
                        }
                    }
                }}
                if let Some((text,thinking))=failed_response.read().clone(){article{class:"editor-ai-message assistant",aria_label:"Received assistant response",small{"Incomplete response"}
                    AssistantRounds {rounds:thinking.rounds,text,thinking:thinking.text,tools:thinking.tools,prefix:65537,open_rounds:thinking.open_rounds,on_open_change:move|(id,open)|{
                        if let Some((_,thoughts))=failed_response.write().as_mut(){remember_open_round(&mut thoughts.open_rounds,id,open);}
                    }}
                }}
            }
            if !error.read().is_empty(){article {role:"alert",aria_label:"Assistant request failure",class:"editor-ai-message assistant editor-ai-request-error",
                p{"I couldn’t complete this request."}
                p{class:"editor-ai-error-reason","{error}"}
                if !pending_message.read().is_empty()&&!running(){button{class:"editor-panel-collapse",title:"Retry request",aria_label:"Retry request",disabled:applying()||switching_model(),onclick:move|_|retry.call(()),RotateCcw{size:14,stroke_width:2}}}
            }}
            }
            div {class:"editor-ai-chat-composer",
                if !history_notice().is_empty(){p {class:"editor-ai-history-notice",role:"status","{history_notice}"}}
                mentions::MentionInput{instruction,items:mentioned_items,session,disabled:running()||applying()||switching_model(),send}
                div {class:"editor-ai-composer-row",
                    div{class:if approval_mode()=="auto_apply"{"editor-ai-approval-picker full-access"}else{"editor-ai-approval-picker"},title:if approval_mode()=="auto_apply"{"Full access to supported editor changes. Originals stay unchanged; Undo is available. Includes relevant image and video-frame inspection."}else{"Ask before sending caption text/images or applying AI edits."},
                        SettingsSelect{aria_label:"Edit approval".to_owned(),selected:approval_mode,leading_icon:if approval_mode()=="auto_apply"{Some(rsx!{ShieldAlert{class:"editor-ai-permission-icon",size:14,stroke_width:2}})}else{None},options:vec![("review_first".into(),"Ask for approval".into()),("auto_apply".into(),"Full access".into())],disabled:approval_saving(),on_change:choose_approval}
                    }
                    SettingsSelect {aria_label:"Chat model".to_owned(),selected:model_profile,disabled:running()||applying()||switching_model()||connection.read().as_ref().is_none_or(|s|s.profiles.is_empty()),options:connection.read().as_ref().map(|s|s.profiles.iter().map(|p|(p.id.clone(),p.name.clone())).collect::<Vec<_>>()).filter(|p|!p.is_empty()).unwrap_or_else(||vec![(String::new(),"Select model".into())]),on_change:choose_model}
                    if running(){button {class:"editor-ai-send-icon",title:"Stop response",aria_label:"Stop response",onclick:cancel,Square {size:16,fill:"currentColor",stroke_width:0}}}
                    else {button {class:"editor-ai-send-icon",title:if ready{"Send message"}else{"Configure a model in settings"},aria_label:"Send message",onclick:move |_|send.call(()),disabled:!ready||instruction.read().trim().is_empty()||applying()||switching_model()||approval_saving(),MoveUp {size:16,stroke_width:2}}}
                }
            }
        }
    }
}
