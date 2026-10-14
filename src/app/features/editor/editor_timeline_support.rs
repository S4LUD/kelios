use super::*;

pub(super) fn editor_timeline_pointer_fraction(element_x: f64) -> Option<f64> {
    let width = editor_timeline_ruler()?.client_width() as f64;
    (width > 0.0).then(|| (element_x / width).clamp(0.0, 1.0))
}

pub(super) fn editor_timeline_ruler() -> Option<web_sys::HtmlElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id("editor-timeline-ruler")?
        .dyn_into::<web_sys::HtmlElement>()
        .ok()
}

pub(super) fn editor_timeline_scroll() -> Option<web_sys::HtmlElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id("editor-timeline-scroll")?
        .dyn_into::<web_sys::HtmlElement>()
        .ok()
}

pub(super) fn sync_editor_timeline_scroll_metrics(
    mut scroll_left: Signal<f64>,
    mut viewport_width: Signal<f64>,
    mut scroll_width: Signal<f64>,
) {
    let Some(scroll) = editor_timeline_scroll() else {
        return;
    };
    scroll_left.set(f64::from(scroll.scroll_left()));
    viewport_width.set(f64::from(scroll.client_width()).max(1.0));
    scroll_width.set(f64::from(scroll.scroll_width()).max(1.0));
}

pub(super) fn timeline_clip_element_id(clip_id: &str) -> String {
    let safe = clip_id
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '-'
            }
        })
        .collect::<String>();
    format!("timeline-clip-{safe}")
}

pub(super) fn element_track_at_pointer(x: f64, y: f64) -> Option<String> {
    let scroll = editor_timeline_scroll()?;
    let viewport = scroll.get_bounding_client_rect();
    if x < viewport.left() || x >= viewport.right() || y < viewport.top() || y >= viewport.bottom() {
        return None;
    }
    let lanes = scroll.query_selector_all(".timeline-lane[data-element-track]").ok()?;
    for index in 0..lanes.length() {
        let Some(lane) = lanes.item(index).and_then(|node| node.dyn_into::<web_sys::Element>().ok()) else { continue; };
        let rect = lane.get_bounding_client_rect();
        if x >= rect.left() && x < rect.right() && y >= rect.top() && y < rect.bottom() {
            return lane.get_attribute("data-element-track");
        }
    }
    None
}

pub(super) fn timeline_drag_positions(
    project: &ProjectManifest,
    drag: Option<&TimelineClipDrag>,
) -> std::collections::HashMap<String, u64> {
    let mut positions = std::collections::HashMap::new();
    let Some(drag) = drag.filter(|drag| {
        drag.ripple && matches!(drag.kind, TimelineClipDragKind::Move)
    }) else {
        return positions;
    };
    let Some(track) = project
        .tracks
        .iter()
        .find(|track| track.clips.iter().any(|clip| clip.id == drag.clip_id))
    else {
        return positions;
    };
    let Some(moved) = track.clips.iter().find(|clip| clip.id == drag.clip_id) else {
        return positions;
    };

    let mut ordered = track
        .clips
        .iter()
        .filter(|clip| clip.id != drag.clip_id)
        .collect::<Vec<_>>();
    ordered.sort_by_key(|clip| clip.timeline_start_ticks);
    let insert_at = ordered
        .iter()
        .position(|clip| {
            drag.proposed_start_ticks
                < clip
                    .timeline_start_ticks
                    .saturating_add(clip.duration_ticks / 2)
        })
        .unwrap_or(ordered.len());
    ordered.insert(insert_at, moved);

    let mut cursor = 0u64;
    for clip in ordered {
        positions.insert(clip.id.clone(), cursor);
        cursor = cursor.saturating_add(clip.duration_ticks);
    }
    positions
}

pub(super) fn finish_timeline_clip_drag(
    mut dragging: Signal<Option<TimelineClipDrag>>,
    pointer_id: i32,
    commit: bool,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
) {
    let Some(mut drag) = dragging.read().clone() else {
        return;
    };
    if drag.committing || drag.pointer_id != pointer_id {
        return;
    }
    let changed = drag.target_track_id != drag.original_track_id
        || drag.proposed_start_ticks != drag.original_start_ticks
        || drag.proposed_duration_ticks != drag.original_duration_ticks;
    let should_commit = commit && changed && drag.drop_valid;
    if should_commit {
        drag.committing = true;
        dragging.set(Some(drag.clone()));
    } else {
        dragging.set(None);
    }
    if let Some(element) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id(&drag.element_id))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = element.release_pointer_capture(drag.pointer_id);
    }
    if !should_commit {
        return;
    }
    let operation = match drag.kind {
        TimelineClipDragKind::Move => {
            if let Some(track_id) = drag.target_track_id {
                submit_editor_drag_edit(EditOperation::MoveElementToTrack {
                    clip_id: drag.clip_id, track_id,
                    timeline_start_ticks: drag.proposed_start_ticks,
                }, dragging, session, busy, error, can_undo, can_redo);
                return;
            }
            let delta = i128::from(drag.proposed_start_ticks)
                - i128::from(drag.original_start_ticks);
            EditOperation::Move {
                clip_id: drag.clip_id,
                delta_ticks: delta.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64,
            }
        }
        TimelineClipDragKind::TrimStart => {
            let delta = i128::from(drag.proposed_start_ticks)
                - i128::from(drag.original_start_ticks);
            EditOperation::TrimStart {
                clip_id: drag.clip_id,
                delta_ticks: delta.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64,
            }
        }
        TimelineClipDragKind::TrimEnd => {
            let delta = i128::from(drag.original_duration_ticks)
                - i128::from(drag.proposed_duration_ticks);
            EditOperation::TrimEnd {
                clip_id: drag.clip_id,
                delta_ticks: delta.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64,
            }
        }
    };
    submit_editor_drag_edit(
        operation,
        dragging,
        session,
        busy,
        error,
        can_undo,
        can_redo,
    );
}

pub(super) fn set_editor_timeline_zoom(
    mut zoom_index: Signal<usize>,
    next_index: usize,
    playhead_fraction: f64,
    scroll_left: Signal<f64>,
    viewport_width: Signal<f64>,
    scroll_width: Signal<f64>,
) {
    if next_index == zoom_index() || next_index >= TIMELINE_ZOOM_LEVELS.len() {
        return;
    }
    zoom_index.set(next_index);
    spawn(async move {
        next_animation_frame().await;
        if let Some(scroll) = editor_timeline_scroll() {
            let target = editor_timeline_ruler()
                .map(|ruler| {
                    f64::from(ruler.offset_left())
                        + f64::from(ruler.client_width()) * playhead_fraction.clamp(0.0, 1.0)
                        - f64::from(scroll.client_width()) / 2.0
                })
                .unwrap_or(0.0);
            scroll.set_scroll_left(target.max(0.0).round() as i32);
        }
        sync_editor_timeline_scroll_metrics(scroll_left, viewport_width, scroll_width);
    });
}

pub(super) fn seek_editor_preview_to_fraction(
    fraction: f64,
    duration_seconds: f64,
    mut playhead_seconds: Signal<f64>,
    playing: bool,
) {
    let target = duration_seconds * fraction.clamp(0.0, 1.0);
    playhead_seconds.set(target);
    seek_editor_media_to_timeline(target, playing);
}

pub(super) fn timeline_track_icon(kind: TrackKind, muted: bool) -> Element {
    let icon = match kind {
        TrackKind::Screen => rsx! { Monitor { size: 18, stroke_width: 2 } },
        TrackKind::Media => rsx! { Clapperboard { size: 18, stroke_width: 2 } },
        TrackKind::Camera => rsx! { Camera { size: 18, stroke_width: 2 } },
        TrackKind::Audio if muted => rsx! { VolumeX { size: 18, stroke_width: 2 } },
        TrackKind::Audio => rsx! { AudioLines { size: 18, stroke_width: 2 } },
        TrackKind::Microphone if muted => rsx! { MicOff { size: 18, stroke_width: 2 } },
        TrackKind::Microphone => rsx! { Mic { size: 18, stroke_width: 2 } },
        TrackKind::SystemAudio if muted => rsx! { VolumeX { size: 18, stroke_width: 2 } },
        TrackKind::SystemAudio => rsx! { Volume2 { size: 18, stroke_width: 2 } },
        TrackKind::Captions => rsx! { Captions { size: 18, stroke_width: 2 } },
        TrackKind::SoundEffects => rsx! { Sparkles { size: 18, stroke_width: 2 } },
        TrackKind::Stickers => rsx! { Image { size: 18, stroke_width: 2 } },
        TrackKind::GeneratedVoice => rsx! { AudioLines { size: 18, stroke_width: 2 } },
        TrackKind::Annotations => rsx! { Pencil { size: 18, stroke_width: 2 } },
    };
    rsx! { span { class: "timeline-track-icon", {icon} } }
}

pub(super) fn finish_editor_scrub(
    mut scrubbing: Signal<bool>,
    mut resume_after_scrub: Signal<bool>,
    pointer_id: Option<i32>,
) {
    if !scrubbing() {
        return;
    }
    scrubbing.set(false);
    if let (Some(ruler), Some(pointer_id)) = (editor_timeline_ruler(), pointer_id) {
        let _ = ruler.release_pointer_capture(pointer_id);
    }
    let should_resume = resume_after_scrub();
    resume_after_scrub.set(false);
    if should_resume
        && let Some(media) = editor_preview_media()
    {
        let _ = media.play();
    }
}
