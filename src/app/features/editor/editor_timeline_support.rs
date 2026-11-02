use super::*;

#[path = "timeline/time_map.rs"]
mod time_map;
pub(super) use time_map::{TimelineTimeMap, current_timeline_time_map};

pub(super) fn timeline_cut_classes(before:bool,after:bool)->&'static str {
    match (before,after) {
        (true,true)=>" cut-before cut-after",
        (true,false)=>" cut-before",
        (false,true)=>" cut-after",
        (false,false)=>"",
    }
}

pub(super) fn context_menu_position(x:f64,y:f64,width:f64,height:f64,menu_width:f64,menu_height:f64)->(f64,f64) {
    let left=x.clamp(12.0,(width-menu_width-12.0).max(12.0));
    let below=y+6.0;
    let top=if below+menu_height<=height-12.0 {below}else{y-menu_height-6.0};
    (left,top.clamp(12.0,(height-menu_height-12.0).max(12.0)))
}

pub(super) fn place_context_menu(id:&str,x:f64,y:f64) {
    let Some(window)=web_sys::window() else{return;};
    let Some(menu)=window.document().and_then(|d|d.get_element_by_id(id)).and_then(|e|e.dyn_into::<web_sys::HtmlElement>().ok()) else{return;};
    let width=window.inner_width().ok().and_then(|v|v.as_f64()).unwrap_or(800.0);
    let height=window.inner_height().ok().and_then(|v|v.as_f64()).unwrap_or(600.0);
    let _=menu.style().set_property("max-height","calc(100dvh - 24px)");
    let _=menu.style().set_property("overflow-y","auto");
    // offset dimensions exclude the scale used by the entrance animation.
    let (left,top)=context_menu_position(x,y,width,height,f64::from(menu.offset_width()),f64::from(menu.offset_height()));
    let _=menu.style().set_property("left",&format!("{left}px"));
    let _=menu.style().set_property("top",&format!("{top}px"));
    let _=menu.style().set_property("visibility","visible");
}

/// Returns an exact edge alignment within a screen-space tolerance. Bounds
/// and gap checks are applied before ranking, so an invalid nearby edge never
/// wins over a valid destination. Frame snapping remains the fallback.
#[cfg(test)]
pub(super) fn magnetic_snap_position(
    raw: f64, bounds: std::ops::RangeInclusive<u64>, end_offset: Option<u64>,
    targets: &[u64], tolerance: f64, valid: impl FnMut(u64) -> bool,
) -> Option<(u64,u64)> {
    magnetic_snap_position_with_distance(raw,bounds,end_offset,targets,tolerance,valid,|a,b|(a-b).abs())
}

pub(super) fn magnetic_snap_position_with_distance(
    raw: f64, bounds: std::ops::RangeInclusive<u64>, end_offset: Option<u64>,
    targets: &[u64], tolerance: f64, mut valid: impl FnMut(u64) -> bool,
    distance_at: impl Fn(f64,f64)->f64,
) -> Option<(u64,u64)> {
    if !raw.is_finite() || !tolerance.is_finite() || tolerance < 0.0 {return None;}
    let mut best=None;
    let mut distance=f64::INFINITY;
    let mut time_distance=f64::INFINITY;
    for &target in targets {
        for offset in [Some(0),end_offset].into_iter().flatten() {
            let Some(position)=target.checked_sub(offset) else {continue;};
            let delta=distance_at(target as f64,raw+offset as f64);
            let actual_delta=(position as f64-raw).abs();
            if bounds.contains(&position) && delta<=tolerance && (delta<distance || (delta==distance && actual_delta<time_distance)) && valid(position) {
                distance=delta;
                time_distance=actual_delta;
                best=Some((position,target));
            }
        }
    }
    best
}

#[cfg(test)]
mod magnetic_snap_tests {
    use super::*;

    #[test]
    fn moving_snaps_either_edge_without_resizing_the_clip() {
        assert_eq!(magnetic_snap_position(997.0,0..=3000,Some(500),&[1000],8.0,|_|true),Some((1000,1000)));
        assert_eq!(magnetic_snap_position(497.0,0..=3000,Some(500),&[1000],8.0,|_|true),Some((500,1000)));
        assert_eq!(magnetic_snap_position(300.0,0..=3000,Some(500),&[100],8.0,|_|true),None);
    }

    #[test]
    fn trimming_aligns_to_exact_audio_edges_instead_of_frame_rounding() {
        assert_eq!(magnetic_snap_position(9_525_000.0,1..=10_000_000,None,&[9_520_000],80_000.0,|_|true),Some((9_520_000,9_520_000)));
        assert_eq!(magnetic_snap_position(3.0,0..=500,None,&[0],8.0,|_|true),Some((0,0)));
        assert_eq!(magnetic_snap_position(499.0,0..=500,None,&[500],8.0,|_|true),Some((500,500)));
    }

    #[test]
    fn snapping_respects_bounds_and_skips_collisions() {
        assert_eq!(magnetic_snap_position(100.0,0..=500,None,&[99,103],8.0,|position|position!=99),Some((103,103)));
        assert_eq!(magnetic_snap_position(100.0,0..=500,None,&[99,103],8.0,|_|false),None);
        assert_eq!(magnetic_snap_position(499.0,0..=500,None,&[501],8.0,|_|true),None);
        assert_eq!(magnetic_snap_position(f64::NAN,0..=500,None,&[0],8.0,|_|true),None);
        assert_eq!(magnetic_snap_position(0.0,0..=500,None,&[0],f64::INFINITY,|_|true),None);
    }

    #[test]
    fn snap_distance_stays_eight_screen_pixels_at_every_zoom() {
        let duration=10_000.0;
        assert_eq!(magnetic_snap_position(71.0,0..=10000,None,&[0],8.0*duration/1000.0,|_|true),Some((0,0)));
        assert_eq!(magnetic_snap_position(71.0,0..=10000,None,&[0],8.0*duration/4000.0,|_|true),None);
        assert_eq!(magnetic_snap_position(19.0,0..=10000,None,&[0],8.0*duration/4000.0,|_|true),Some((0,0)));
    }

    #[test]
    fn equal_distance_targets_have_stable_priority() {
        assert_eq!(magnetic_snap_position(100.0,0..=500,None,&[98,102],8.0,|_|true),Some((98,98)));
    }
}

#[cfg(test)]
mod clip_drag_threshold_tests {
    use super::*;

    fn armed_drag() -> TimelineClipDrag {
        TimelineClipDrag {
            snap_target:None,
            audio:false,
            original_track_id: Some("elements-1".into()), target_track_id: Some("elements-1".into()),
            drop_valid: true, clip_id: "element".into(), element_id: "timeline-clip-element".into(),
            pointer_id: 1, pointer_start_x: 100.0, pointer_start_y: 200.0, active: false,
            kind: TimelineClipDragKind::Move, original_start_ticks: 0, proposed_start_ticks: 0,
            original_duration_ticks: 1_000_000, proposed_duration_ticks: 1_000_000,
            ripple: false, committing: false,
        }
    }

    #[test]
    fn click_and_small_jitter_never_activate_or_commit_a_drag() {
        let mut drag = armed_drag();
        assert!(!drag.activate_at(100.0, 200.0));
        assert!(!drag.activate_at(103.0, 201.0));
        assert!(!drag.activate_at(f64::NAN, 200.0));
        drag.proposed_start_ticks = 10;
        assert!(!drag.should_commit(true));
        let project = ProjectManifest::new("click", 3.0, 30);
        drag.ripple = true;
        assert!(timeline_drag_positions(&project, Some(&drag)).is_empty());
    }

    #[test]
    fn element_drag_activates_in_both_axes_and_stays_active_until_release() {
        for point in [(104.0, 200.0), (100.0, 204.0)] {
            let mut drag = armed_drag();
            assert!(drag.activate_at(point.0, point.1));
            assert!(drag.activate_at(100.0, 200.0));
            assert!(!drag.should_commit(true), "returning to the original state is a no-op");
            drag.target_track_id = Some("elements-2".into());
            assert!(drag.should_commit(true));
            assert!(!drag.should_commit(false));
            drag.drop_valid = false;
            assert!(!drag.should_commit(true));
            drag.drop_valid = true;
            drag.committing = true;
            assert!(!drag.should_commit(true));
        }
    }

    #[test]
    fn trim_and_screen_drag_require_horizontal_movement() {
        for kind in [TimelineClipDragKind::TrimStart, TimelineClipDragKind::TrimEnd, TimelineClipDragKind::Move] {
            let mut drag = armed_drag();
            drag.kind = kind;
            drag.original_track_id = None;
            drag.target_track_id = None;
            assert!(!drag.activate_at(100.0, 220.0));
            assert!(!drag.activate_at(103.0, 220.0));
            assert!(drag.activate_at(104.0, 220.0));
        }
    }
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

pub(super) fn element_track_at_pointer(x: f64, y: f64, audio: bool) -> Option<String> {
    let scroll = editor_timeline_scroll()?;
    let viewport = scroll.get_bounding_client_rect();
    if x < viewport.left() || x >= viewport.right() || y < viewport.top() || y >= viewport.bottom() {
        return None;
    }
    let lanes = scroll.query_selector_all(if audio {".timeline-lane[data-layer-kind='audio']"}else{".timeline-lane[data-layer-kind='element']"}).ok()?;
    for index in 0..lanes.length() {
        let Some(lane) = lanes.item(index).and_then(|node| node.dyn_into::<web_sys::Element>().ok()) else { continue; };
        let rect = lane.get_bounding_client_rect();
        if x >= rect.left() && x < rect.right() && y >= rect.top() && y < rect.bottom() {
            return lane.get_attribute("data-layer-track");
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
        drag.active && drag.ripple && matches!(drag.kind, TimelineClipDragKind::Move|TimelineClipDragKind::TrimEnd)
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
    if matches!(drag.kind,TimelineClipDragKind::TrimEnd) {
        let old_end=moved.timeline_start_ticks.saturating_add(moved.duration_ticks);
        let delta=i128::from(drag.proposed_duration_ticks)-i128::from(drag.original_duration_ticks);
        for clip in &track.clips {
            let start=if clip.id!=moved.id && clip.timeline_start_ticks>=old_end {
                (i128::from(clip.timeline_start_ticks)+delta).max(0) as u64
            }else{clip.timeline_start_ticks};
            positions.insert(clip.id.clone(),start);
        }
        extend_linked_drag_positions(project,&mut positions);
        return positions;
    }

    let target_end=drag.proposed_start_ticks.saturating_add(moved.duration_ticks);
    if !track.clips.iter().any(|clip|clip.id!=moved.id
        && drag.proposed_start_ticks<clip.timeline_start_ticks.saturating_add(clip.duration_ticks)
        && clip.timeline_start_ticks<target_end) {
        positions.insert(moved.id.clone(),drag.proposed_start_ticks);
        extend_linked_drag_positions(project,&mut positions);
        return positions;
    }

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
        cursor=cursor.saturating_add(clip.transition_out.filter(|effect|effect.inserted).map_or(0,|effect|effect.duration_ticks));
    }
    extend_linked_drag_positions(project,&mut positions);
    positions
}

fn extend_linked_drag_positions(project:&ProjectManifest,positions:&mut std::collections::HashMap<String,u64>) {
    for group in &project.linked_clips {
        let timings=project.selection_timing_preview(group,kelios_project::SelectionTransform::Move,0);
        let delta=timings.iter().find_map(|(id,start,_)|positions.get(id)
            .filter(|next|**next!=*start).map(|next|i128::from(*next)-i128::from(*start)));
        if let Some(delta)=delta {for (id,start,_) in timings {
            positions.entry(id).or_insert((i128::from(start)+delta).max(0) as u64);
        }}
    }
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
    let should_commit = drag.should_commit(commit);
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
                let operation=if drag.audio {EditOperation::MoveAudioToTrack {clip_id:drag.clip_id,track_id,timeline_start_ticks:drag.proposed_start_ticks}}
                    else {EditOperation::MoveElementToTrack {clip_id:drag.clip_id,track_id,timeline_start_ticks:drag.proposed_start_ticks}};
                submit_editor_drag_edit(operation, dragging, session, busy, error, can_undo, can_redo);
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
