use super::*;

pub(super) fn use_chat_submission(
    state: ChatSignals,
    apply_changes: EventHandler<bool>,
) -> (EventHandler<()>, EventHandler<()>) {
    let ChatSignals {
        session,
        mut comparison,
        selected_clip,
        connection,
        mut messages,
        mut pending_message,
        mut history_start,
        switching_model,
        mut instruction,
        mut running,
        mut streaming_text,
        mut streaming_thinking,
        stream_ready,
        stream_error,
        mut stream_sequence,
        mut stream_owner,
        applying,
        mut phase,
        mut error,
        mut request_id,
        mut result,
        mut review,
        mut applied_revision,
        confirmed_approval_mode,
        approval_saving,
        mut failed_response,
        active_signal,
        mut owner_epoch,
        ..
    } = state;
    let send = use_callback(move |()| {
        if !pro_ui().access().ai_editing {
            request_pro(
                "AI-assisted editing requires Pro and your own provider key. Basic editing remains Free.",
            );
            return;
        }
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
            let listener_deadline = js_sys::Date::now() + 5000.0;
            while !*stream_ready.peek() {
                if *owner_epoch.peek() != epoch || !*active_signal.peek() {
                    return;
                }
                if !stream_error.peek().is_empty() {
                    error.set(stream_error.peek().clone());
                    running.set(false);
                    return;
                }
                if js_sys::Date::now() > listener_deadline {
                    error.set(
                        "Chat stream listener did not start. Reopen the assistant panel.".into(),
                    );
                    running.set(false);
                    return;
                }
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
                            append_chat_message(
                                messages,
                                history_start,
                                "user",
                                sent_instruction.clone(),
                            );
                            append_chat_message(
                                messages,
                                history_start,
                                "assistant",
                                plan.message.clone(),
                            );
                            if let Some((_, _, thinking)) = messages.write().last_mut() {
                                *thinking = plan.thinking.clone();
                            }
                            let auto_apply = plan.auto_apply
                                && plan.proposal.is_some()
                                && error.peek().is_empty()
                                && confirmed_approval_mode.peek().as_str() == "auto_apply"
                                && !approval_saving();
                            result.set(Some(plan));
                            if auto_apply {
                                apply_changes.call(true);
                            }
                        }
                        Ok(_) => {
                            pending_message.set(String::new());
                            discard(request_id.peek().clone()).await;
                            phase.set("Canceled or stale response ignored".into());
                        }
                        Err(e) => {
                            let text = streaming_text.peek().clone();
                            let thinking = streaming_thinking.peek().clone();
                            if !text.is_empty() || !thinking.is_empty() {
                                failed_response.set(Some((text, thinking)));
                            }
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
        if running() || applying() || switching_model() || !instruction.peek().is_empty() {
            return;
        }
        let text = pending_message.peek().clone();
        if text.trim().is_empty() {
            return;
        }
        instruction.set(text);
        send.call(());
    });
    (send, retry)
}
