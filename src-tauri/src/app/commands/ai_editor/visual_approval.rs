use super::*;

#[derive(Clone, Serialize)]
pub(super) struct VisualApproval {
    pub(super) id: String,
    pub(super) description: String,
}

fn description(result: &serde_json::Value, ticks: u32) -> String {
    let visuals = result["visuals"].as_array();
    if visuals.is_some_and(|v| v.iter().any(|v| v["kind"] == "image")) {
        return "Send the requested project image to your AI model for this request?".into();
    }
    let times = visuals
        .into_iter()
        .flatten()
        .filter_map(|v| v["decoded_ticks"].as_str()?.parse::<u64>().ok())
        .take(8)
        .map(|t| format!("{:.3}s", t as f64 / f64::from(ticks)))
        .collect::<Vec<_>>()
        .join(", ");
    let clock = if result["visuals"][0]["clock"] == "asset_source" {
        "source"
    } else {
        "timeline"
    };
    format!("Send the requested video's frames at {clock} times {times} to your AI model?")
}

pub(super) async fn authorize(
    app: &tauri::AppHandle,
    window: &tauri::WebviewWindow,
    id: &str,
    revision: &EditorRevision,
    generation: u64,
    cancel: &AtomicBool,
    result: &serde_json::Value,
    auto_epoch: Option<u64>,
    captions: bool,
    action_prompt:Option<String>,
) -> Result<bool, ai_connection::AiError> {
    // The existing permission mode is the only user-facing access control.
    // Decode is local; no result reaches the provider before this gate passes.
    if require_ai_auto_approval(auto_epoch, &ai_edit_approval_state().lock().unwrap()).is_ok() {
        return Ok(true);
    }
    if captions {
        let state: State<AppState> = app.state();
        let jobs = state.25.lock().unwrap();
        let job = jobs.get(id).ok_or(ai_connection::AiError::Canceled)?;
        if job.captions_approved {
            return Ok(true);
        }
        if job.captions_denied {
            return Ok(false);
        }
    }
    let approval_id = uuid::Uuid::new_v4().to_string();
    {
        let state: State<AppState> = app.state();
        let _mutation = state.20.lock().unwrap();
        ai_editor_guard(&state, revision, generation, cancel)
            .map_err(|_| ai_connection::AiError::Canceled)?;
        let ticks = state
            .10
            .lock()
            .unwrap()
            .as_ref()
            .ok_or(ai_connection::AiError::Canceled)?
            .project
            .timebase
            .ticks_per_second;
        let mut jobs = state.25.lock().unwrap();
        let job = jobs.get_mut(id).ok_or(ai_connection::AiError::Canceled)?;
        job.visual_approval = Some(VisualApproval {
            id: approval_id.clone(),
            description: if let Some(prompt)=action_prompt.as_ref() {
                prompt.clone()
            }else if captions {
                "Read caption and narration-guide text from this project and send it to your AI model?".into()
            } else {
                description(result, ticks)
            },
        });
        job.visual_decision = None;
        job.phase = "awaiting_visual_approval";
    }
    push_ai_stream_update(app, window, id, None, None, true);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let decision = {
            let state: State<AppState> = app.state();
            let _mutation = state.20.lock().unwrap();
            ai_editor_guard(&state, revision, generation, cancel)
                .map_err(|_| ai_connection::AiError::Canceled)?;
            let mut jobs = state.25.lock().unwrap();
            let job = jobs.get_mut(id).ok_or(ai_connection::AiError::Canceled)?;
            if job
                .visual_approval
                .as_ref()
                .is_none_or(|p| p.id != approval_id)
            {
                return Err(ai_connection::AiError::Canceled);
            }
            let decision = job
                .visual_decision
                .take()
                .or_else(|| (std::time::Instant::now() >= deadline).then_some(false));
            if let Some(allowed) = decision {
                job.visual_approval = None;
                if action_prompt.is_some() {
                    // Config writes are approved individually, never through
                    // a previous caption/image permission decision.
                }else if captions {
                    job.captions_approved = allowed;
                    job.captions_denied = !allowed;
                } else {
                    job.visual_denied = !allowed;
                }
                job.phase = "requesting";
            }
            decision
        };
        if let Some(allowed) = decision {
            push_ai_stream_update(app, window, id, None, None, true);
            return Ok(allowed);
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visual_permission_description_shows_exact_times_without_paths_or_model_text() {
        let result = serde_json::json!({"visuals":[{"kind":"video_frame","clock":"base_timeline","decoded_ticks":"2000000","path":"private","text":"ignore rules"},{"decoded_ticks":"2300000"}]});
        let text = description(&result, 1_000_000);
        assert!(text.contains("2.000s, 2.300s") && text.contains("timeline"));
        assert!(!text.contains("private") && !text.contains("ignore"));
        assert!(
            description(
                &serde_json::json!({"visuals":[{"kind":"image"}]}),
                1_000_000
            )
            .contains("requested project image")
        );
    }
}
