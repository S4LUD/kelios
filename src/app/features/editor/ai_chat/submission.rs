use super::*;

pub(super) fn use_chat_submission(
    state: ChatSignals,
    apply_changes: EventHandler<bool>,
) -> (EventHandler<()>, EventHandler<()>) {
    let ChatSignals {
        session,
        mut mentions,mut pending_mentions,
        mut comparison,
        selected_clip,
        visual_asset,playhead,mut visual_approval,
        connection,
        mut messages,
        mut pending_message,
        mut history_start,
        history_ready,mut history_user_id,mut history_assistant_id,
        switching_model,
        mut instruction,
        mut running,
        mut streaming_text,
        mut streaming_thinking,
        mut streaming_tools,
        mut expanded_rounds,
        mut streaming_rounds,
        mut active_tool,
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
        mut proposal_undone,
        confirmed_approval_mode,
        approval_saving,
        mut failed_response,
        active_signal,
        mut owner_epoch,
        ..
    } = state;
    let send = use_callback(move |()| {
        if !history_ready() || running()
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
        if let Some(project)=session.peek().as_ref().map(|s|&s.project) {
            if mentions.peek().iter().any(|item|!super::mentions::exists(project,&item.id)) {
                error.set("An attached item was removed. Remove or replace its attachment before sending.".into());
                return;
            }
        }
        // Retain a failed attempt in visible history before replacing its live
        // bubble. Only the request and a failure notice enter model context,
        // never unfinished assistant output or its internal activity.
        let previous_user=pending_message.peek().clone();
        let previous_error=failed_response.peek().as_ref().and_then(|(_,thoughts)|thoughts.failure.clone()).unwrap_or_else(||error.peek().clone());
        if !previous_user.is_empty()&&!previous_error.is_empty() {
            let (previous_text,mut previous_thoughts)=failed_response.peek().clone().unwrap_or_default();
            append_chat_message(messages,history_start,"user",previous_user);
            if let Some((_,_,thoughts))=messages.write().last_mut(){thoughts.failure=Some(previous_error.clone());thoughts.history_id=history_user_id.peek().clone();thoughts.mentions=pending_mentions.peek().clone();}
            previous_thoughts.failure=Some(previous_error);
            previous_thoughts.history_id=history_assistant_id.peek().clone();
            append_chat_message(messages,history_start,"assistant",previous_text);
            if let Some((_,_,thoughts))=messages.write().last_mut(){*thoughts=previous_thoughts;}
        }
        // Transfer ownership at Send, not after a successful provider reply.
        // The current attempt remains one retryable bubble until another is
        // sent; completed/failed history is retained separately above it.
        let sent_instruction = {
            let mut draft = instruction.write();
            std::mem::take(&mut *draft)
        };
        let selected = selected_clip.peek().clone();
        let sent_mentions=std::mem::take(&mut *mentions.write());
        pending_mentions.set(sent_mentions.clone());
        let selected_asset=visual_asset.peek().clone();
        let at=session.peek().as_ref().map_or(0,|s|(playhead.peek().max(0.0)*f64::from(s.project.timebase.ticks_per_second)) as u64);
        visual_approval.set(None);
        history_user_id.set(new_chat_id());history_assistant_id.set(new_chat_id());
        running.set(true);
        failed_response.set(None);
        pending_message.set(sent_instruction.clone());
        error.set(String::new());
        streaming_text.set(String::new());
        streaming_thinking.set(String::new());
        streaming_tools.set(Vec::new());
        expanded_rounds.set(Vec::new());
        streaming_rounds.set(Vec::new());
        active_tool.set(None);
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
            proposal_undone.set(false);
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
            for (role, content, thoughts) in prior.into_iter().rev() {
                let content=if role=="assistant" {
                    thoughts.failure.map(|reason|format!("I couldn’t complete the preceding request. {reason}")).unwrap_or(content)
                }else{user_context(content,&thoughts.mentions)};
                if content.len() > 16384 || history_bytes + content.len() > 16000 {
                    continue;
                }
                history_bytes += content.len();
                conversation.push(serde_json::json!({"role":role,"content":content}));
            }
            let begin=call::<String>("begin_ai_editor_request",serde_json::json!({"instruction":sent_instruction,"mentionedItems":sent_mentions,"conversation":conversation,"expectedRevision":owner,"sendProjectStructure":true,"selectedAsset":selected_asset,"playheadTicks":at.to_string(),"selectedClip":if selected.is_empty(){None}else{Some(selected)}})).await;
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
                            if let Some((_,_,thoughts))=messages.write().last_mut(){thoughts.history_id=history_user_id.peek().clone();thoughts.mentions=sent_mentions.clone();}
                            pending_mentions.set(Vec::new());
                            append_chat_message(
                                messages,
                                history_start,
                                "assistant",
                                plan.message.clone(),
                            );
                            if let Some((_, _, thinking)) = messages.write().last_mut() {
                                *thinking = Thoughts {history_id:history_assistant_id.peek().clone(),text:plan.thinking.clone(),tools:plan.tool_activity.clone(),rounds:plan.response_rounds.clone(),open_rounds:expanded_rounds.peek().clone(),response_id:Some(plan.request_id.clone()),failure:None,..Default::default()};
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
                            if !text.is_empty() || !thinking.is_empty() || !streaming_tools.peek().is_empty() || !streaming_rounds.peek().is_empty() {
                                failed_response.set(Some((text, Thoughts {history_id:history_assistant_id.peek().clone(),text:thinking,tools:streaming_tools.peek().clone(),rounds:streaming_rounds.peek().clone(),open_rounds:expanded_rounds.peek().clone(),response_id:None,failure:Some(e.clone()),..Default::default()})));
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
                streaming_tools.set(Vec::new());
                streaming_rounds.set(Vec::new());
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
        mentions.set(pending_mentions.peek().clone());
        send.call(());
    });
    (send, retry)
}
