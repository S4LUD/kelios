use super::*;

pub(super) fn append_chat_message(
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

pub(super) fn prune_unanswered_turns(messages: &mut Vec<(String, String, String)>) {
    while messages.last().is_some_and(|(role, _, _)| role == "user") {
        messages.pop();
    }
}
pub(super) fn distinct_thinking(content: &str, thinking: &str) -> bool {
    let thinking = thinking.trim();
    !thinking.is_empty() && !content.contains(thinking)
}
pub(super) fn newer_stream_update(
    expected: &str,
    last: u64,
    received: &str,
    sequence: u64,
) -> bool {
    !expected.is_empty() && expected == received && sequence > last
}

#[derive(Clone, Deserialize)]
pub(super) struct Proposal {
    pub(super) proposal_id: String,
    pub(super) approval_token: String,
    pub(super) revision: EditorRevisionInfo,
}
#[derive(Clone, Deserialize)]
pub(super) struct Plan {
    #[serde(default)]
    pub(super) auto_apply: bool,
    pub(super) request_id: String,
    pub(super) message: String,
    #[serde(default)]
    pub(super) thinking: String,
    pub(super) proposal: Option<Proposal>,
}
#[derive(Clone, Deserialize)]
pub(super) struct Change {
    pub(super) target: String,
    pub(super) field: String,
    pub(super) before: serde_json::Value,
    pub(super) after: serde_json::Value,
}
#[derive(Clone, Deserialize)]
pub(super) struct Review {
    pub(super) changes: Vec<Change>,
    pub(super) total: usize,
    pub(super) before_duration: String,
    pub(super) after_duration: String,
    pub(super) generated_assets: usize,
    pub(super) before_canvas: Option<(u32, u32)>,
    pub(super) after_canvas: Option<(u32, u32)>,
    pub(super) affected_tracks: Vec<(String, usize)>,
}
#[derive(Deserialize)]
pub(super) struct Applied {
    pub(super) session: EditorSessionInfo,
    pub(super) can_undo: bool,
    pub(super) can_redo: bool,
    pub(super) durable_receipt: bool,
}
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct StreamPush {
    pub(super) ready: bool,
    pub(super) error: String,
    pub(super) request_id: String,
    pub(super) sequence: String,
    pub(super) text: String,
    pub(super) thinking: String,
}
pub(super) fn revision(session: Signal<Option<EditorSessionInfo>>) -> Option<EditorRevisionInfo> {
    session.peek().as_ref()?.edit_revision.clone()
}
pub(super) async fn refresh_snapshot(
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
pub(super) fn ticks_seconds(value: &str, timebase: u32) -> String {
    value
        .parse::<u64>()
        .ok()
        .map(|v| format!("{:.1}s", v as f64 / f64::from(timebase.max(1))))
        .unwrap_or_else(|| "Unknown".into())
}
pub(super) fn review_summary(review: &Review, timebase: u32) -> Vec<String> {
    let mut lines = Vec::new();
    if review.before_duration != review.after_duration {
        lines.push(format!(
            "Length: {} → {}",
            ticks_seconds(&review.before_duration, timebase),
            ticks_seconds(&review.after_duration, timebase)
        ));
    }
    if let (Some((a, b)), Some((c, d))) = (review.before_canvas, review.after_canvas) {
        if (a, b) != (c, d) {
            lines.push(format!("Video size: {a} × {b} → {c} × {d}"));
        }
    }
    for change in &review.changes {
        let line = match change.field.as_str() {
            "speed_milli" => match (change.before.as_u64(), change.after.as_u64()) {
                (Some(a), Some(b)) => {
                    Some(format!("Speed: {}× → {}×", speed_label(a), speed_label(b)))
                }
                _ => None,
            },
            "gain_milli" => match (change.before.as_u64(), change.after.as_u64()) {
                (Some(a), Some(b)) => Some(format!("Volume: {}% → {}%", a / 10, b / 10)),
                _ => None,
            },
            "captions_enabled" => Some(
                if change.after == true {
                    "Turn captions on"
                } else {
                    "Turn captions off"
                }
                .into(),
            ),
            "caption_style" => Some("Update caption style".into()),
            "muted" => Some(
                if change.after == true {
                    "Mute audio"
                } else {
                    "Unmute audio"
                }
                .into(),
            ),
            "timeline_start_ticks" => Some("Move clips on the timeline".into()),
            "source_start_ticks" => Some("Trim the video".into()),
            "duration_ticks" | "source_duration_ticks" | "schema_version" => None,
            "text" => Some("Update text or captions".into()),
            "aspect" | "padding_percent" | "background_rgb" => {
                Some("Update video layout or background".into())
            }
            _ => {
                if change.target.contains("/video_adjustments/") {
                    Some(format!("Adjust {}", change.field.replace('_', " ")))
                } else if change.target.contains("/transcripts/") {
                    Some("Update captions".into())
                } else if change.target.contains("/visual/") {
                    Some("Update framing or appearance".into())
                } else if change.target.contains("/audio/") {
                    Some("Adjust audio".into())
                } else {
                    None
                }
            }
        };
        if let Some(line) = line {
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
    }
    if review.generated_assets > 0 {
        lines.push("Add new text or graphics".into());
    }
    if lines.is_empty() {
        lines.push("Update your video".into());
    }
    lines
}
pub(super) fn speed_label(value: u64) -> String {
    format!("{:.2}", value as f64 / 1000.0)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}
pub(super) fn remap_time(before: &ProjectManifest, after: &ProjectManifest, seconds: f64) -> f64 {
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

pub(super) async fn discard(id: String) {
    if !id.is_empty() {
        let _ = call::<()>(
            "cancel_ai_editor_request",
            serde_json::json!({"requestId":id}),
        )
        .await;
    }
}
