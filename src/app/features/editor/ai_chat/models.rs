use super::*;

#[derive(Clone,Debug,PartialEq,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TimelineMention {pub(super) id:String,pub(super) label:String}
pub(super) fn user_context(text:String,mentions:&[TimelineMention])->String {
    if mentions.is_empty(){text}else{format!("{text}\n\nAttached timeline references (historical IDs; resolve against the current project): {}",serde_json::to_string(mentions).unwrap_or_default())}
}

#[derive(Clone,Debug,PartialEq,Deserialize,Serialize)]
pub(super) struct ToolActivity {pub(super) name:String,pub(super) thinking_offset:usize,pub(super) finished:bool}
#[derive(Clone,Debug,PartialEq,Deserialize,Serialize)]
pub(super) struct ResponseRound {pub(super) id:u32,pub(super) text:String,pub(super) thinking:String,pub(super) tool_activity:Vec<ToolActivity>}
pub(super) fn response_groups(rounds:Vec<ResponseRound>)->Vec<ResponseRound> {
    let mut groups:Vec<ResponseRound>=Vec::new();
    for mut round in rounds {
        if let Some(pending)=groups.last_mut().filter(|group|group.text.trim().is_empty()) {
            let separator=if !pending.thinking.is_empty()&&!round.thinking.is_empty(){"\n"}else{""};
            let offset=pending.thinking.len()+separator.len();
            pending.thinking.push_str(separator);pending.thinking.push_str(&round.thinking);
            for tool in &mut round.tool_activity {tool.thinking_offset=tool.thinking_offset.saturating_add(offset);}
            pending.tool_activity.extend(round.tool_activity);pending.text=round.text;
        }else{groups.push(round);}
    }
    groups
}
pub(super) fn valid_response_rounds(rounds:&[ResponseRound])->bool {
    rounds.len()<=8&&rounds.iter().enumerate().all(|(index,round)|round.id as usize==index&&round.text.len()<=16384&&round.thinking.len()<=16384
        &&round.tool_activity.len()<=32&&round.tool_activity.iter().all(|tool|!tool.name.is_empty()&&tool.name.len()<=80&&tool.thinking_offset<=16384
            &&tool.name.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'_')))
        &&rounds.iter().map(|r|r.tool_activity.len()).sum::<usize>()<=32
}
#[derive(Clone,Debug,Default,PartialEq,Deserialize,Serialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Thoughts {pub(super) history_id:String,pub(super) text:String,pub(super) tools:Vec<ToolActivity>,pub(super) rounds:Vec<ResponseRound>,pub(super) open_rounds:Vec<u32>,pub(super) mentions:Vec<TimelineMention>,#[serde(skip)] pub(super) response_id:Option<String>,pub(super) failure:Option<String>}
pub(super) fn new_chat_id()->String {format!("chat-{}-{}",js_sys::Date::now() as u64,js_sys::Math::random().to_bits())}
pub(super) fn remember_open_round(opened:&mut Vec<u32>,id:u32,open:bool) {
    if open {if !opened.contains(&id){opened.push(id);}}else{opened.retain(|value|*value!=id);}
}
pub(super) enum ActivityPart {Thought(String),Tool(ToolActivity)}
pub(super) fn activity_status(content:&str,tools:&[ToolActivity],active:bool,paused:bool,tool:Option<&str>)->(String,String,bool) {
    if paused {return ("Waiting for approval".into(),"Waiting for approval".into(),false);}
    if active {
        if let Some(name)=tool {
            return (format!("Running {}",name.replace('_'," ")),format!("Running {name}"),true);
        }
    }
    if let Some(last)=tools.last() {
        // A network round starting after a fast tool does not itself mean new
        // reasoning arrived. Keep the real completed action until it does.
        if !active||content.len()<=last.thinking_offset {
            let state=if last.finished {"Ran"}else if active {"Running"}else{"Stopped"};
            return (format!("{state} {}",last.name.replace('_'," ")),format!("{state} {}",last.name),active&&!last.finished);
        }
    }
    let label=if active {"Thinking"}else{"Thoughts"};
    (label.into(),label.into(),active)
}
fn append_thought(parts:&mut Vec<ActivityPart>,mut text:&str) {
    while !text.is_empty() {
        let mut end=text.len().min(16384);while !text.is_char_boundary(end){end-=1;}
        parts.push(ActivityPart::Thought(text[..end].into()));text=&text[end..];
    }
}
pub(super) fn activity_parts(content:&str,tools:&[ToolActivity])->Vec<ActivityPart> {
    let mut parts=Vec::new();let mut start=0;
    for tool in tools.iter().take(32) {
        let mut end=tool.thinking_offset.min(content.len()).max(start);
        while !content.is_char_boundary(end) {end-=1;}
        if end>start {append_thought(&mut parts,&content[start..end]);}
        parts.push(ActivityPart::Tool(tool.clone()));start=end;
    }
    if start<content.len() {append_thought(&mut parts,&content[start..]);}
    parts
}

pub(super) fn append_chat_message(
    mut messages: Signal<Vec<(String, String, Thoughts)>>,
    mut history_start: Signal<usize>,
    role: &str,
    content: String,
) {
    let mut values = messages.write();
    values.push((role.into(), content, Thoughts {history_id:new_chat_id(),..Default::default()}));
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

pub(super) fn prune_unanswered_turns(messages: &mut Vec<(String, String, Thoughts)>) {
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
    pub(super) response_rounds:Vec<ResponseRound>,
    #[serde(default)]
    pub(super) tool_activity:Vec<ToolActivity>,
    #[serde(default)]
    pub(super) workflows:Vec<ai_workflows::Workflow>,
    #[serde(default)]
    pub(super) workflow_revision:Option<EditorRevisionInfo>,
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
#[derive(Clone,PartialEq,Deserialize)]
pub(super) struct VisualApproval {pub(super) id:String,pub(super) description:String}
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct StreamPush {
    pub(super) response_rounds:Vec<ResponseRound>,
    pub(super) tool_activity:Vec<ToolActivity>,
    #[serde(default)]
    pub(super) active_tool: Option<String>,
    pub(super) visual_approval:Option<VisualApproval>,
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
        let line = if change.target.contains("/timeline_pauses") {
            Some("Update timeline pauses".into())
        } else if change.target.contains("/linked_clips") {
            Some("Update clip links".into())
        } else if change.target.contains("/transition_out") {
            Some("Update transitions".into())
        } else if change.target.contains("/clip_video_adjustments") {
            Some("Update clip filters or enhancements".into())
        } else if change.target.contains("/element_designs") {
            Some("Update text or shape design".into())
        } else if change.target.contains("/caption_highlight") {
            Some("Update caption word highlighting".into())
        } else if change.target.contains("/canvas_pattern") || change.target.contains("/canvas_follow") || change.target.contains("/output_canvas/") {
            Some("Update video layout or background".into())
        } else {match change.field.as_str() {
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
        }};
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
