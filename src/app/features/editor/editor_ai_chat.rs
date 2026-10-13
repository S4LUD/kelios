use super::setup::{Status, call};
use super::*;
use lucide_dioxus::ShieldAlert;

fn append_chat_message(
    mut messages: Signal<Vec<(String, String, String)>>,
    mut history_start: Signal<usize>,
    role: &str,
    content: String,
) {
    let mut values = messages.write();
    values.push((role.into(), content, String::new()));
    let excess = values.len().saturating_sub(128);
    if excess > 0 {
        values.drain(..excess);
    }
    drop(values);
    if excess > 0 {
        let start = history_start.peek().saturating_sub(excess);
        history_start.set(start);
    }
}

fn prune_unanswered_turns(messages: &mut Vec<(String, String, String)>) {
    while messages.last().is_some_and(|(role, _, _)| role == "user") {messages.pop();}
}
fn distinct_thinking(content: &str, thinking: &str) -> bool {
    let thinking=thinking.trim();
    !thinking.is_empty() && !content.contains(thinking)
}
fn newer_stream_update(expected:&str,last:u64,received:&str,sequence:u64) -> bool {
    !expected.is_empty() && expected==received && sequence>last
}

#[derive(Clone, Deserialize)]
struct Proposal {
    proposal_id: String,
    approval_token: String,
    revision: EditorRevisionInfo,
}
#[derive(Clone, Deserialize)]
struct Plan {
    #[serde(default)]
    auto_apply: bool,
    request_id: String,
    message: String,
    #[serde(default)]
    thinking: String,
    proposal: Option<Proposal>,
}
#[derive(Clone, Deserialize)]
struct Change {
    target: String,
    field: String,
    before: serde_json::Value,
    after: serde_json::Value,
}
#[derive(Clone, Deserialize)]
struct Review {
    changes: Vec<Change>,
    total: usize,
    before_duration: String,
    after_duration: String,
    generated_assets: usize,
    before_canvas: Option<(u32, u32)>,
    after_canvas: Option<(u32, u32)>,
    affected_tracks: Vec<(String, usize)>,
}
#[derive(Deserialize)]
struct Applied {
    session: EditorSessionInfo,
    can_undo: bool,
    can_redo: bool,
    durable_receipt: bool,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct StreamPush {
    ready: bool,
    error: String,
    request_id: String,
    sequence: String,
    text: String,
    thinking: String,
}
fn revision(session: Signal<Option<EditorSessionInfo>>) -> Option<EditorRevisionInfo> {
    session.peek().as_ref()?.edit_revision.clone()
}
async fn refresh_snapshot(
    mut session: Signal<Option<EditorSessionInfo>>,
) -> Result<EditorSessionInfo, String> {
    let raw = invoke("get_editor_session", JsValue::UNDEFINED).await;
    let next = serde_wasm_bindgen::from_value::<Option<EditorSessionInfo>>(raw)
        .map_err(|_| "Could not refresh editor snapshot.".to_owned())?
        .ok_or("Editor project closed.")?;
    if session.peek().as_ref().is_none_or(|current| {
        current.native_session_id() != next.native_session_id()
            || current.output_path != next.output_path
    }) {
        return Err("Project changed; submit a new request.".into());
    }
    session.set(Some(next.clone()));
    Ok(next)
}
fn ticks_seconds(value: &str, timebase: u32) -> String {
    value
        .parse::<u64>()
        .ok()
        .map(|v| format!("{:.1}s", v as f64 / f64::from(timebase.max(1))))
        .unwrap_or_else(|| "Unknown".into())
}
fn review_summary(review: &Review, timebase: u32) -> Vec<String> {
    let mut lines=Vec::new();
    if review.before_duration!=review.after_duration {
        lines.push(format!("Length: {} → {}",ticks_seconds(&review.before_duration,timebase),ticks_seconds(&review.after_duration,timebase)));
    }
    if let (Some((a,b)),Some((c,d)))=(review.before_canvas,review.after_canvas) {
        if (a,b)!=(c,d){lines.push(format!("Video size: {a} × {b} → {c} × {d}"));}
    }
    for change in &review.changes {
        let line=match change.field.as_str() {
            "speed_milli" => match(change.before.as_u64(),change.after.as_u64()) {
                (Some(a),Some(b))=>Some(format!("Speed: {}× → {}×",speed_label(a),speed_label(b))),_=>None,
            },
            "gain_milli"=>match(change.before.as_u64(),change.after.as_u64()){
                (Some(a),Some(b))=>Some(format!("Volume: {}% → {}%",a/10,b/10)),_=>None,
            },
            "captions_enabled"=>Some(if change.after==true{"Turn captions on"}else{"Turn captions off"}.into()),
            "caption_style"=>Some("Update caption style".into()),
            "muted"=>Some(if change.after==true{"Mute audio"}else{"Unmute audio"}.into()),
            "timeline_start_ticks"=>Some("Move clips on the timeline".into()),
            "source_start_ticks"=>Some("Trim the video".into()),
            "duration_ticks"|"source_duration_ticks"|"schema_version"=>None,
            "text"=>Some("Update text or captions".into()),
            "aspect"|"padding_percent"|"background_rgb"=>Some("Update video layout or background".into()),
            _=>if change.target.contains("/video_adjustments/"){
                Some(format!("Adjust {}",change.field.replace('_'," ")))
            }else if change.target.contains("/transcripts/"){Some("Update captions".into())}
            else if change.target.contains("/visual/"){Some("Update framing or appearance".into())}
            else if change.target.contains("/audio/"){Some("Adjust audio".into())}
            else{None},
        };
        if let Some(line)=line {if !lines.contains(&line){lines.push(line);}}
    }
    if review.generated_assets>0{lines.push("Add new text or graphics".into());}
    if lines.is_empty(){lines.push("Update your video".into());}
    lines
}
fn speed_label(value: u64) -> String {
    format!("{:.2}",value as f64/1000.0).trim_end_matches('0').trim_end_matches('.').to_owned()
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
fn remap_time(before: &ProjectManifest, after: &ProjectManifest, seconds: f64) -> f64 {
    let ticks = (seconds.max(0.0) * f64::from(before.timebase.ticks_per_second)).round() as u64;
    let original = before
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Screen)
        .flat_map(|t| &t.clips)
        .find(|c| {
            ticks >= c.timeline_start_ticks
                && ticks < c.timeline_start_ticks.saturating_add(c.duration_ticks)
        });
    let Some(original) = original else {
        return seconds.clamp(0.0, after.duration_seconds());
    };
    let source = original.source_start_ticks
        + original.source_offset_at(ticks - original.timeline_start_ticks);
    let candidate = after
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Screen)
        .flat_map(|t| &t.clips)
        .filter(|c| c.asset_id == original.asset_id)
        .min_by_key(|c| {
            let end = c
                .source_start_ticks
                .saturating_add(c.source_duration_ticks())
                .saturating_sub(1);
            (
                source.abs_diff(source.clamp(c.source_start_ticks, end.max(c.source_start_ticks))),
                c.id != original.id,
                c.timeline_start_ticks,
            )
        });
    candidate
        .map(|c| {
            let at = source.clamp(
                c.source_start_ticks,
                c.source_start_ticks
                    .saturating_add(c.source_duration_ticks())
                    .saturating_sub(1)
                    .max(c.source_start_ticks),
            );
            (c.timeline_start_ticks + c.timeline_offset_at(at - c.source_start_ticks)) as f64
                / f64::from(after.timebase.ticks_per_second.max(1))
        })
        .unwrap_or(seconds)
        .clamp(0.0, after.duration_seconds())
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
async fn discard(id: String) {
    if !id.is_empty() {
        let _ = call::<()>(
            "cancel_ai_editor_request",
            serde_json::json!({"requestId":id}),
        )
        .await;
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
    let mut messages = use_signal(|| Vec::<(String, String, String)>::new());
    let mut pending_message = use_signal(String::new);
    let mut history_start = use_signal(|| 0usize);
    let mut model_profile = use_signal(String::new);
    let mut switching_model = use_signal(|| false);
    let mut connection_epoch = use_signal(|| 0u64);
    let mut history_project = use_signal(|| {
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
    let mut stream_ready = use_signal(|| false);
    let mut stream_error = use_signal(String::new);
    let mut stream_evaluator = use_signal(|| None::<document::Eval>);
    let mut stream_sequence = use_signal(|| 0u64);
    let mut stream_owner = use_signal(|| None::<EditorRevisionInfo>);
    let mut applying = use_signal(|| false);
    let mut phase = use_signal(|| "Ready".to_owned());
    let mut error = use_signal(String::new);
    let mut request_id = use_signal(String::new);
    let mut result = use_signal(|| None::<Plan>);
    let mut review = use_signal(|| None::<Review>);
    let mut applied_revision = use_signal(|| None::<EditorRevisionInfo>);
    let mut approval_mode=use_signal(||"review_first".to_owned());
    let mut confirmed_approval_mode=use_signal(||"review_first".to_owned());
    let mut approval_saving=use_signal(||false);
    let mut failed_response=use_signal(||None::<(String,String)>);
    let mut active_signal = use_signal(|| active);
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
    use_effect(use_reactive!(|(active,)| {
        active_signal.set(active);
        let epoch = connection_epoch.peek().wrapping_add(1);
        connection_epoch.set(epoch);
        if active {
            switching_model.set(true);
            spawn(async move {
                match call::<String>("get_ai_edit_approval",serde_json::json!({})).await {
                    Ok(mode) if *active_signal.peek() && *connection_epoch.peek()==epoch=>{approval_mode.set(mode.clone());confirmed_approval_mode.set(mode);},
                    Err(e) if *active_signal.peek() && *connection_epoch.peek()==epoch=>{approval_mode.set("review_first".into());confirmed_approval_mode.set("review_first".into());error.set(e);},
                    _=>{},
                }
                let response = call::<Status>("get_ai_connection", serde_json::json!({})).await;
                if *active_signal.peek() && *connection_epoch.peek() == epoch {
                    match response {
                        Ok(s) => {
                            model_profile.set(s.active_profile.clone().unwrap_or_default());
                            connection.set(Some(s));
                        }
                        Err(e) => {
                            connection.set(None);
                            error.set(e);
                        }
                    }
                    switching_model.set(false);
                }
            });
        }
        if !active {
            invalidate_request.call(());
            switching_model.set(false);
        }
    }));
    use_effect(move || {
        let project = session
            .read()
            .as_ref()
            .map(|s| s.output_path.clone())
            .unwrap_or_default();
        if project != *history_project.peek() {
            failed_response.set(None);
            history_project.set(project);
            messages.set(Vec::new());
            history_start.set(0);
            instruction.set(String::new());
            invalidate_request.call(());
        }
    });
    use_effect(move || {
        let current = session
            .read()
            .as_ref()
            .and_then(|s| s.edit_revision.clone());
        let expected = result
            .read()
            .as_ref()
            .and_then(|r| r.proposal.as_ref().map(|p| p.revision.clone()));
        if expected.is_some()
            && current != expected
            && !applying()
            && applied_revision.peek().is_none()
        {
            comparison.set(None);
            phase.set("Stale proposal — regenerate for the current project".into());
        }
    });
    use_future(move || async move {
        let mut listener=document::eval(include_str!("../../../../assets/editor-ai-stream.js"));
        stream_evaluator.set(Some(listener));
        while let Ok(update)=listener.recv::<StreamPush>().await {
            if update.ready {stream_ready.set(true);continue;}
            if !update.error.is_empty() {stream_error.set(update.error);continue;}
            let Ok(sequence)=update.sequence.parse::<u64>() else {continue;};
            if !*running.peek() || !*active_signal.peek() || !newer_stream_update(&request_id.peek(),*stream_sequence.peek(),&update.request_id,sequence)
                || revision(session)!=*stream_owner.peek()
                || update.text.len()>16384 || update.thinking.len()>16384 {continue;}
            stream_sequence.set(sequence);
            phase.set(if update.text.is_empty() && !update.thinking.is_empty() {"Thinking…"}else{"Responding…"}.into());
            // An empty delta at a new tool/reasoning round is not a request
            // to erase prose the user has already received.
            if !update.text.is_empty() && *streaming_text.peek()!=update.text {streaming_text.set(update.text);}
            if *streaming_thinking.peek()!=update.thinking {streaming_thinking.set(update.thinking);}
        }
    });
    use_drop(move || {
        if let Some(listener)=*stream_evaluator.peek() {let _=listener.send(serde_json::json!({"stop":true}));}
        comparison.set(None);
        let id = request_id.peek().clone();
        wasm_bindgen_futures::spawn_local(discard(id));
    });
    let apply_changes=use_callback(move |automatic:bool| {
        if applying()||(!automatic&&running()){return;}
        let Some(p)=result.peek().as_ref().and_then(|r|r.proposal.clone()) else{return;};
        applying.set(true);
        spawn(async move{
            let _queue=editor_commands::wait_for_editor_edits().await;
            comparison.set(None);
            if revision(session)!=Some(p.revision.clone())||!*active_signal.peek(){
                applying.set(false);error.set("Your video changed. Review an updated edit first.".into());return;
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
    let send = use_callback(move |()| {
        if !pro_ui().access().ai_editing { request_pro("AI-assisted editing requires Pro and your own provider key. Basic editing remains Free."); return; }
        if running()
            || applying()
            || switching_model()
            || approval_saving()
            || instruction.peek().trim().is_empty()
            || !connection.peek().as_ref().is_some_and(|s| {
                s.has_key && !s.model.trim().is_empty() && s.active_profile.is_some()
            })
        {
            return;
        }
        // Transfer ownership at Send, not after a successful provider reply.
        // A failed attempt remains one retryable bubble, never composer text
        // or an extra turn in the successful conversation history.
        let sent_instruction = {
            let mut draft = instruction.write();
            std::mem::take(&mut *draft)
        };
        running.set(true);
        failed_response.set(None);
        pending_message.set(sent_instruction.clone());
        error.set(String::new());
        streaming_text.set(String::new());
        streaming_thinking.set(String::new());
        stream_sequence.set(0);
        let epoch = owner_epoch.peek().wrapping_add(1);
        owner_epoch.set(epoch);
        phase.set("Preparing context…".into());
        spawn(async move {
            // Subscribe before inference begins: never miss the first chunk.
            let listener_deadline=js_sys::Date::now()+5000.0;
            while !*stream_ready.peek() {
                if *owner_epoch.peek()!=epoch || !*active_signal.peek() {return;}
                if !stream_error.peek().is_empty() {error.set(stream_error.peek().clone());running.set(false);return;}
                if js_sys::Date::now()>listener_deadline {error.set("Chat stream listener did not start. Reopen the assistant panel.".into());running.set(false);return;}
                next_animation_frame().await;
            }
            let _queue = editor_commands::wait_for_editor_edits().await;
            if *owner_epoch.peek() != epoch || !*active_signal.peek() {
                return;
            }
            if let Err(e) = refresh_snapshot(session).await {
                if *owner_epoch.peek() == epoch {
                    error.set(e);
                    running.set(false);
                }
                return;
            }
            if *owner_epoch.peek() != epoch || !*active_signal.peek() {
                return;
            }
            let Some(owner) = revision(session) else {
                running.set(false);
                return;
            };
            stream_owner.set(Some(owner.clone()));
            // Sending authorizes this request's bounded conversation and
            // structural metadata, not transcript text or media upload.
            let grant: Option<serde_json::Value> = None;
            let old = request_id.peek().clone();
            comparison.set(None);
            discard(old).await;
            if *owner_epoch.peek() != epoch || !*active_signal.peek() {
                return;
            }
            error.set(String::new());
            result.set(None);
            review.set(None);
            applied_revision.set(None);
            phase.set("Preparing context…".into());
            {
                let mut saved = messages.write();
                prune_unanswered_turns(&mut saved);
                let start = (*history_start.peek()).min(saved.len());
                history_start.set(start);
            }
            let prior = messages
                .peek()
                .iter()
                .skip(history_start())
                .rev()
                .take(8)
                .cloned()
                .collect::<Vec<_>>();
            let mut conversation = Vec::new();
            let mut history_bytes = 0usize;
            for (role, content, _thinking) in prior.into_iter().rev() {
                if content.len() > 16384 || history_bytes + content.len() > 16000 {
                    continue;
                }
                history_bytes += content.len();
                conversation.push(serde_json::json!({"role":role,"content":content}));
            }
            let selected = selected_clip.peek().clone();
            let begin=call::<String>("begin_ai_editor_request",serde_json::json!({"instruction":sent_instruction,"conversation":conversation,"expectedRevision":owner,"sendProjectStructure":true,"transcriptGrant":grant,"analysisGrant":null,"selectedClip":if selected.is_empty(){None}else{Some(selected)}})).await;
            drop(_queue); // Never hold the ordinary edit queue while networking.
            match begin {
                Ok(id) => {
                    if *owner_epoch.peek() != epoch || !*active_signal.peek() {
                        discard(id).await;
                        return;
                    }
                    request_id.set(id.clone());
                    if !*active_signal.peek() {
                        discard(id).await;
                        running.set(false);
                        return;
                    }
                    let response =
                        call::<Plan>("run_ai_editor_request", serde_json::json!({"requestId":id}))
                            .await;
                    if *owner_epoch.peek() != epoch {
                        return;
                    }
                    match response {
                        Ok(plan)
                            if plan.request_id == *request_id.peek()
                                && revision(session).as_ref() == Some(&owner)
                                && *active_signal.peek() =>
                        {
                            if let Some(p) = &plan.proposal {
                                let reviewed=call::<Review>("get_ai_proposal_review",serde_json::json!({"proposalId":p.proposal_id,"offset":0,"limit":20})).await;
                                if *owner_epoch.peek() != epoch || !*active_signal.peek() {
                                    return;
                                }
                                match reviewed {
                                    Ok(r) => review.set(Some(r)),
                                    Err(e) => error.set(e),
                                }
                                phase.set("Proposal ready — not applied".into());
                            } else {
                                phase.set("Ready".into());
                            }
                            streaming_text.set(String::new());
                            pending_message.set(String::new());
                            append_chat_message(messages, history_start, "user", sent_instruction.clone());
                            append_chat_message(
                                messages,
                                history_start,
                                "assistant",
                                plan.message.clone(),
                            );
                            if let Some((_,_,thinking))=messages.write().last_mut() {*thinking=plan.thinking.clone();}
                            let auto_apply=plan.auto_apply&&plan.proposal.is_some()&&error.peek().is_empty()
                                &&confirmed_approval_mode.peek().as_str()=="auto_apply"&&!approval_saving();
                            result.set(Some(plan));
                            if auto_apply {apply_changes.call(true);}
                        }
                        Ok(_) => {
                            pending_message.set(String::new());
                            discard(request_id.peek().clone()).await;
                            phase.set("Canceled or stale response ignored".into());
                        }
                        Err(e) => {
                            let text=streaming_text.peek().clone();let thinking=streaming_thinking.peek().clone();
                            if !text.is_empty()||!thinking.is_empty(){failed_response.set(Some((text,thinking)));}
                            streaming_text.set(String::new());
                            error.set(e);
                            phase.set("Failed — nothing applied".into());
                        }
                    }
                }
                Err(e) => {
                    error.set(e);
                    phase.set("Could not start request".into());
                }
            }
            if *owner_epoch.peek() == epoch {
                streaming_text.set(String::new());
                streaming_thinking.set(String::new());
                running.set(false);
            }
        });
    });
    let retry = use_callback(move |()| {
        if running() || applying() || switching_model() || !instruction.peek().is_empty() { return; }
        let text = pending_message.peek().clone();
        if text.trim().is_empty() { return; }
        instruction.set(text);
        send.call(());
    });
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
    let choose_approval=use_callback(move|mode:String|{
        if approval_saving(){return;}
        let old=confirmed_approval_mode.peek().clone();approval_saving.set(true);
        spawn(async move{
            match call::<String>("set_ai_edit_approval",serde_json::json!({"mode":mode})).await{
                Ok(saved)=>{approval_mode.set(saved.clone());confirmed_approval_mode.set(saved);},
                Err(e)=>{if mode=="review_first"{approval_mode.set(mode.clone());confirmed_approval_mode.set(mode);}else{approval_mode.set(old);}error.set(e);},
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
