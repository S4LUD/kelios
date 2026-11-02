use super::*;

pub(super) fn use_chat_connection(
    active: bool,
    state: ChatSignals,
    invalidate_request: EventHandler<()>,
) {
    let ChatSignals {
        session,
        mut comparison,
        mut connection,
        mut messages,
        mut history_start,
        mut model_profile,
        mut switching_model,
        mut connection_epoch,
        mut history_project,
        mut instruction,
        mut mentions,mut pending_mentions,
        applying,
        mut phase,
        mut error,
        mut result,
        mut review,
        mut applied_revision,
        running,
        mut approval_mode,
        mut confirmed_approval_mode,
        mut failed_response,
        mut active_signal,
        ..
    } = state;
    use_effect(use_reactive!(|(active,)| {
        active_signal.set(active);
        let epoch = connection_epoch.peek().wrapping_add(1);
        connection_epoch.set(epoch);
        if active {
            switching_model.set(true);
            spawn(async move {
                match call::<String>("get_ai_edit_approval", serde_json::json!({})).await {
                    Ok(mode) if *active_signal.peek() && *connection_epoch.peek() == epoch => {
                        approval_mode.set(mode.clone());
                        confirmed_approval_mode.set(mode);
                    }
                    Err(e) if *active_signal.peek() && *connection_epoch.peek() == epoch => {
                        approval_mode.set("review_first".into());
                        confirmed_approval_mode.set("review_first".into());
                        error.set(e);
                    }
                    _ => {}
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
            let retained=result.peek().as_ref().filter(|p|!p.workflows.is_empty()&&!running()&&(p.proposal.is_none()||applied_revision.peek().is_some())).cloned();
            if let Some(mut plan)=retained {
                plan.proposal=None;plan.auto_apply=false;
                plan.workflow_revision=applied_revision.peek().clone().or(plan.workflow_revision);
                result.set(Some(plan));review.set(None);applied_revision.set(None);
            } else {invalidate_request.call(());}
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
            mentions.set(Vec::new());pending_mentions.set(Vec::new());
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
}

pub(super) fn use_chat_stream(state: ChatSignals) {
    let ChatSignals {
        mut streaming_tools,
        mut streaming_rounds,
        mut active_tool,
        mut visual_approval,
        session,
        mut comparison,
        running,
        mut streaming_text,
        mut streaming_thinking,
        mut stream_ready,
        mut stream_error,
        mut stream_evaluator,
        mut stream_sequence,
        stream_owner,
        mut phase,
        request_id,
        active_signal,
        ..
    } = state;
    use_future(move || async move {
        let mut listener =
            document::eval(include_str!("../../../../../assets/editor-ai-stream.js"));
        stream_evaluator.set(Some(listener));
        while let Ok(update) = listener.recv::<StreamPush>().await {
            if update.ready {
                stream_ready.set(true);
                continue;
            }
            if !update.error.is_empty() {
                stream_error.set(update.error);
                continue;
            }
            let Ok(sequence) = update.sequence.parse::<u64>() else {
                continue;
            };
            if !*running.peek()
                || !*active_signal.peek()
                || !newer_stream_update(
                    &request_id.peek(),
                    *stream_sequence.peek(),
                    &update.request_id,
                    sequence,
                )
                || revision(session) != *stream_owner.peek()
                || update.text.len() > 16384
                || update.thinking.len() > 16384
            {
                continue;
            }
            stream_sequence.set(sequence);
            if update.visual_approval.as_ref().is_some_and(|v|v.id.len()>128||v.description.len()>1024){continue;}
            if update.active_tool.as_ref().is_some_and(|name|name.len()>80||name.is_empty()||!name.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'_')){continue;}
            if update.tool_activity.len()>32||update.tool_activity.iter().any(|tool|tool.name.len()>80||tool.name.is_empty()||tool.thinking_offset>16384
                ||!tool.name.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'_')){continue;}
            if !valid_response_rounds(&update.response_rounds){continue;}
            let has_rounds=!update.response_rounds.is_empty();
            streaming_rounds.set(update.response_rounds);
            active_tool.set(update.active_tool);
            streaming_tools.set(update.tool_activity);
            visual_approval.set(update.visual_approval);
            phase.set(
                if update.text.is_empty() && !update.thinking.is_empty() {
                    "Thinking…"
                } else {
                    "Responding…"
                }
                .into(),
            );
            // An empty delta at a new tool/reasoning round is not a request
            // to erase prose the user has already received.
            if (has_rounds||!update.text.is_empty()) && *streaming_text.peek() != update.text {
                streaming_text.set(update.text);
            }
            if *streaming_thinking.peek() != update.thinking {
                streaming_thinking.set(update.thinking);
            }
        }
    });
    use_drop(move || {
        if let Some(listener) = *stream_evaluator.peek() {
            let _ = listener.send(serde_json::json!({"stop":true}));
        }
        comparison.set(None);
        let id = request_id.peek().clone();
        wasm_bindgen_futures::spawn_local(discard(id));
    });
}
