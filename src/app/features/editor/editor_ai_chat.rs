use super::setup::{Status, call};
use super::*;
use lucide_dioxus::ShieldAlert;

#[path = "ai_chat/lifecycle.rs"]
mod lifecycle;
#[path = "ai_chat/models.rs"]
mod models;
#[path = "ai_chat/state.rs"]
mod state;
#[path = "ai_chat/submission.rs"]
mod submission;

use self::models::*;
use lifecycle::{use_chat_connection, use_chat_stream};
use state::ChatSignals;
use submission::use_chat_submission;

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
    fn old_duplicate_and_other_request_stream_updates_are_ignored() {
        assert!(newer_stream_update("current",2,"current",3));
        assert!(!newer_stream_update("current",2,"current",2));
        assert!(!newer_stream_update("current",2,"current",1));
        assert!(!newer_stream_update("current",2,"previous",9));
        assert!(!newer_stream_update("",0,"",1));
    }
    #[test]
    fn failed_retries_are_removed_but_successful_repeated_turns_are_preserved() {
        let complete = vec![("user".into(),"hello".into(),String::new()),("assistant".into(),"Hi".into(),String::new()),
            ("user".into(),"hello".into(),String::new()),("assistant".into(),"Hi again".into(),String::new())];
        let mut messages = complete.clone();
        messages.extend([(String::from("user"),String::from("failed"),String::new()),(String::from("user"),String::from("failed"),String::new())]);
        prune_unanswered_turns(&mut messages);
        assert_eq!(messages, complete);
        let mut only_failed = vec![(String::from("user"),String::from("failed"),String::new())];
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
    let messages = use_signal(|| Vec::<(String, String, String)>::new());
    let mut pending_message = use_signal(String::new);
    let history_start = use_signal(|| 0usize);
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
    let mut instruction = use_signal(String::new);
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
    let mut show_thinking = use_signal(|| false);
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
    let mut approval_mode = use_signal(|| "review_first".to_owned());
    let mut confirmed_approval_mode = use_signal(|| "review_first".to_owned());
    let mut approval_saving = use_signal(|| false);
    let failed_response = use_signal(|| None::<(String, String)>);
    let active_signal = use_signal(|| active);
    use_effect(move || {
        let _count = messages.read().len();
        let _pending = pending_message.read().clone();
        let _stream = streaming_text.read().clone();
        let _thinking = streaming_thinking.read().clone();
        if *active_signal.peek() {
            let _ = document::eval(
                "requestAnimationFrame(() => { const panel = document.querySelector('.editor-ai-chat-thread'); if (panel) panel.scrollTop = panel.scrollHeight; });",
            );
        }
    });
    let mut owner_epoch = use_signal(|| 0u64);
    let state = ChatSignals {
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
        instruction,
        running,
        streaming_text,
        streaming_thinking,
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
        approval_mode,
        confirmed_approval_mode,
        approval_saving,
        failed_response,
        active_signal,
        owner_epoch,
    };
    let invalidate_request = use_callback(move |()| {
        pending_message.set(String::new());
        streaming_text.set(String::new());
        streaming_thinking.set(String::new());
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
                    append_chat_message(messages,history_start,"assistant","Changes applied. You can undo them.".into());
                    if !value.durable_receipt {error.set("Changes saved; recovery is pending. Do not apply again.".into());}
                },
                Ok(_)=>{},Err(e)=>error.set(e),
            }
            applying.set(false);
        });
    });
    let (send, retry) = use_chat_submission(state, apply_changes);
    let cancel = move |_| async move {
        pending_message.set(String::new());
        streaming_text.set(String::new());
        streaming_thinking.set(String::new());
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
                append_chat_message(
                    messages,
                    history_start,
                    "assistant",
                    "You undid the last applied proposal.".into(),
                );
                phase.set("Proposal undone. Use normal Redo if needed.".into());
                result.set(None);
                review.set(None);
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
    let ready = connection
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
    rsx! {
        section {class:"editor-ai-chat",aria_label:"AI editing requests",
            div {class:"editor-ai-chat-thread",
            div {class:"editor-ai-messages",role:"log",aria_label:"Conversation",aria_live:"polite",
                for (index,(role,content,thinking)) in messages.read().iter().enumerate(){article {key:"{index}",class:if role=="user"{"editor-ai-message user"}else{"editor-ai-message assistant"},aria_label:if role=="user"{"Your message"}else{"Assistant message"},if role=="assistant"{small {"Assistant"}if distinct_thinking(content,thinking){details {class:"editor-ai-thinking",open:show_thinking(),summary {onclick:move |e|{e.prevent_default();show_thinking.set(!show_thinking());},"Thinking"}MarkdownReply {source:thinking.clone(),index:index+512}}}MarkdownReply {source:content.clone(),index}}else{p {"{content}"}}}}
                if !pending_message.read().is_empty() {article {class:"editor-ai-message user",aria_label:"Your submitted message",
                    p {"{pending_message}"}
                }}
                if !streaming_text.read().is_empty() || !streaming_thinking.read().is_empty() {article {class:"editor-ai-message assistant",aria_label:"Assistant response in progress",aria_busy:running(),small {"Assistant"}if distinct_thinking(&streaming_text.read(),&streaming_thinking.read()){details {class:"editor-ai-thinking",open:show_thinking(),summary {onclick:move |e|{e.prevent_default();show_thinking.set(!show_thinking());},"Thinking"}MarkdownReply {source:streaming_thinking.read().clone(),index:384}}}MarkdownReply {source:streaming_text.read().clone(),index:128}}}
                if let Some((text,thinking))=failed_response.read().clone(){article{class:"editor-ai-message assistant",aria_label:"Received assistant response",small{"Assistant"}
                    if !thinking.is_empty()&&!text.contains(thinking.trim()){details{class:"editor-ai-thinking",open:show_thinking(),summary{onclick:move|e|{e.prevent_default();show_thinking.set(!show_thinking());},"Thinking"}MarkdownReply{source:thinking,index:385}}}
                    MarkdownReply{source:text,index:129}
                }}
            }
            if !error.read().is_empty(){div {role:"alert",class:"editor-ai-request-error",title:"{error}",
                small{"Couldn’t finish this request."}
                if !pending_message.read().is_empty()&&!running(){button{class:"editor-panel-collapse",title:"Retry request",aria_label:"Retry request",disabled:applying()||switching_model(),onclick:move|_|retry.call(()),RotateCcw{size:14,stroke_width:2}}}
            }}
            if plan.is_some() {
                if let Some(r)=r {
                    div {class:"editor-ai-review",
                        div {class:"editor-ai-review-heading",
                            strong {if applied_revision.read().is_some(){"Changes applied"}else{"Proposed changes"}}
                            if applied_revision.read().is_none(){button{class:"editor-panel-collapse",title:"Discard changes",aria_label:"Discard proposed changes",disabled:applying(),onclick:cancel,X{size:16}}}
                        }
                        for line in review_summary(&r,base_time){p{class:"editor-ai-review-line","{line}"}}
                        if r.changes.iter().any(|change|change.field=="speed_milli")&&r.affected_tracks.iter().any(|(kind,_)|matches!(kind.as_str(),"system_audio"|"microphone"|"audio")){small{class:"editor-ai-help","Audio timing updates with the video."}}
                        if r.changes.len()<r.total {button {class:"editor-ai-review-more",onclick:more,"See more changes"}}
                    }
                    if applied_revision.read().is_none() {
                        if stale {small{class:"editor-ai-help","Your video changed. Ask again for an updated edit."}}
                        div {class:"editor-ai-review-actions",
                            button {class:"editor-ai-secondary",onclick:compare,disabled:stale||applying(),Play{size:14},if comparison.read().is_some(){"Original"}else{"Preview"}}
                            button {class:"editor-tool-import",onclick:apply,disabled:stale||applying()||running(),if applying(){"Applying…"}else{"Apply changes"}}
                        }
                        if comparison.read().is_some() {
                            if let Some(candidate)=comparison.read().as_ref() {
                                SettingsSlider {value:comparison_time(),min:0.0,max:candidate.project.duration_seconds(),step:0.01,class:"editor-ai-compare-slider",aria_label:"Proposal preview time".to_owned(),disabled:false,oninput:move |v|comparison_time.set(v),oncommit:move |v|comparison_time.set(v)}
                            }
                        }
                    }else {div{class:"editor-ai-applied-actions",button {class:"editor-ai-undo-action",title:"Undo changes",onclick:undo,disabled:applying()||current_revision!=applied_revision(),Undo2{size:14,stroke_width:2},"Undo changes"}}}
                }
            }
            }
            div {class:"editor-ai-chat-composer",
                textarea {id:"ai-edit-instruction",aria_label:"Message the assistant",rows:"1",maxlength:"8192",placeholder:"Ask a question or describe an edit…",value:"{instruction}",disabled:running()||applying()||switching_model(),oninput:move |e| {instruction.set(e.value());invalidate_request.call(());},onkeydown:move |e|{if e.key()==Key::Enter&&!e.modifiers().shift()&&!e.is_composing(){e.prevent_default();send.call(());}}}
                div {class:"editor-ai-composer-row",
                    div{class:if approval_mode()=="auto_apply"{"editor-ai-approval-picker full-access"}else{"editor-ai-approval-picker"},title:if approval_mode()=="auto_apply"{"Full access to supported editor changes. Originals stay unchanged; Undo is available. Media uploads still need separate approval."}else{"Ask before applying AI edits."},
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
