use super::*;

/// Ctrl-click only toggles selection. Single edge resizes and presses
/// on a selected group share a horizontal gesture and pending-save preview.
pub(crate) fn arm(id: &str, element: &str, event: &PointerEvent, mode: SelectionTransform) -> bool {
    let Some(mut context) = try_consume_context::<TimelineSelection>() else {
        return false;
    };
    if (context.busy)() || context.drag.peek().as_ref().is_some_and(|d| d.committing) {
        return true;
    }
    if event.data().trigger_button() != Some(dioxus::html::input_data::MouseButton::Primary) {
        return false;
    }
    let Some(active) = context.session.read().clone() else {
        return false;
    };
    if !active
        .project
        .selectable_timeline_ids()
        .iter()
        .any(|item| item == id)
    {
        return false;
    }
    context.suppress_click.set(false);
    if event.modifiers().ctrl() {
        event.prevent_default();
        event.stop_propagation();
        let group=active.project.expand_linked_ids(&[id.to_owned()]);
        let (next, primary) = if group.len()>1 {
            let mut next=context.ids.peek().clone();
            if group.iter().all(|id|next.contains(id)) {next.retain(|id|!group.contains(id));}
            else {next.extend(group);next.sort();next.dedup();}
            if next.len()>512 {return true;}
            let primary=next.last().cloned().unwrap_or_default();(next,primary)
        }else{toggle_selection(context.ids.peek().clone(), id)};
        context.ids.set(next);
        context.on_select.call(primary);
        context.suppress_click.set(true);
        return true;
    }
    let chosen = context.ids.peek().clone();
    let group = active.project.expand_linked_ids(&[id.to_owned()]);
    let chosen = if group.len()>1 && !chosen.contains(&id.to_owned()) {group} else {active.project.expand_linked_ids(&chosen)};
    // Unlinked footage retains normal reorder/ripple and free-gap gestures.
    if chosen.len()<=1 && active.project.tracks.iter().filter(|track|track.kind==TrackKind::Screen)
        .flat_map(|track|&track.clips).any(|clip|clip.id==id) {return false;}
    let Some(ids) = gesture_ids(chosen, id, mode) else {
        return false;
    };
    if ids != *context.ids.peek() {
        context.ids.set(ids.clone());
        context.on_select.call(id.to_owned());
    }
    event.prevent_default();
    event.stop_propagation();
    context.suppress_click.set(false);
    if let Some(button) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(element))
    {
        let _ = button.set_pointer_capture(event.data().pointer_id());
    }
    context.playing.set(false);
    if let Some(media) = editor_preview_media() {
        let _ = media.pause();
    }
    sync_editor_preview_audio((context.playhead)(), false, false);
    let native = active.native_session_id();
    context.drag.set(Some(GroupDrag {
        project: active.project,
        ids,
        anchor: id.to_owned(),
        mode,
        pointer: event.data().pointer_id(),
        element: element.to_owned(),
        x: event.data().client_coordinates().x,
        delta: 0,
        active: false,
        committing: false,
        owner: active.output_path,
        native,
        revision: active.edit_revision,
        snap: None,
        timings: Vec::new(),
    }));
    true
}

/// Single edge resizes need the same pending-save preview as groups. Single
/// clip moves retain their existing reorder and cross-lane gestures.
pub(super) fn gesture_ids(
    selected: Vec<String>,
    id: &str,
    mode: SelectionTransform,
) -> Option<Vec<String>> {
    if selected.len() > 1 && selected.iter().any(|item| item == id) {
        return Some(selected);
    }
    if mode != SelectionTransform::Move {
        return Some(vec![id.to_owned()]);
    }
    None
}

pub(crate) fn move_pointer(event: &PointerEvent) -> bool {
    let Some(mut context) = try_consume_context::<TimelineSelection>() else {
        return false;
    };
    let Some(mut drag) = context
        .drag
        .peek()
        .clone()
        .filter(|d| d.pointer == event.data().pointer_id() && !d.committing)
    else {
        return false;
    };
    event.prevent_default();
    event.stop_propagation();
    if !same_owner(&drag, context.session.peek().as_ref())
        || context
            .session
            .peek()
            .as_ref()
            .is_none_or(|s| s.project != drag.project)
        || (context.busy)()
    {
        finish(event, false);
        return true;
    }
    if !event
        .data()
        .held_buttons()
        .contains(dioxus::html::input_data::MouseButton::Primary)
    {
        finish(event, false);
        return true;
    }
    let dx = event.data().client_coordinates().x - drag.x;
    if !dx.is_finite() || (!drag.active && dx.abs() < 4.0) {
        return true;
    }
    drag.active = true;
    let width = editor_timeline_support::editor_timeline_ruler()
        .map(|r| r.get_bounding_client_rect().width())
        .unwrap_or_default();
    if width <= 0.0 {
        return true;
    }
    let Ok((lower, upper)) = drag.project.selection_delta_bounds(&drag.ids, drag.mode) else {
        return true;
    };
    let time_map=editor_timeline_support::TimelineTimeMap::new(&drag.project);
    let Some((_,start,len))=drag.project.selection_timing_preview(&drag.ids,SelectionTransform::Move,0).into_iter().find(|(id,..)|id==&drag.anchor) else {return true;};
    let anchor=if matches!(drag.mode,SelectionTransform::TrimEnd) {start.saturating_add(len)}else{start};
    let raw = time_map.drag_delta(anchor,dx,width);
    let frame = (u64::from(drag.project.timebase.ticks_per_second)
        * u64::from(drag.project.frame_rate.denominator.max(1))
        / u64::from(drag.project.frame_rate.numerator.max(1)))
    .max(1) as f64;
    let mut delta = ((raw / frame).round() * frame)
        .clamp(lower as f64, upper as f64)
        .round() as i64;
    drag.snap = None;
    if (context.snapping)() && !event.modifiers().alt() {
        let available = drag.project.selectable_timeline_ids();
        let mut targets = drag
            .project
            .selection_timing_preview(&available, SelectionTransform::Move, 0)
            .into_iter()
            .filter(|(id, _, _)| !drag.ids.contains(id))
            .flat_map(|(_, start, len)| [start, start + len])
            .collect::<Vec<_>>();
        targets.extend(
            drag.project
                .tracks
                .iter()
                .filter(|t| !matches!(t.kind, TrackKind::Audio | TrackKind::Stickers))
                .flat_map(|t| &t.clips)
                .flat_map(|c| {
                    [
                        c.timeline_start_ticks,
                        c.timeline_start_ticks + c.duration_ticks,
                    ]
                }),
        );
        targets.extend([
            0,
            drag.project.duration_ticks,
            ((context.playhead)().max(0.0) * f64::from(drag.project.timebase.ticks_per_second))
                .round() as u64,
        ]);
        let tolerance = 8.0 / width * time_map.display_duration() as f64;
        for clip in drag.project.tracks.iter().flat_map(|track|&track.clips).filter(|clip|!drag.ids.contains(&clip.id)) {
            for cue in drag.project.story_cues_for_clip(clip) {targets.extend([cue.start_ticks,cue.end_ticks]);}
        }
        let mut anchors = Vec::new();
        for (_, start, len) in
            drag.project
                .selection_timing_preview(&drag.ids, SelectionTransform::Move, 0)
        {
            let edges = match drag.mode {
                SelectionTransform::Move => vec![start, start + len],
                SelectionTransform::TrimStart => vec![start],
                SelectionTransform::TrimEnd => vec![start + len],
            };
            anchors.extend(edges);
        }
        if let Some((snapped, target)) =
            magnetic_group_delta_with_distance(raw, (lower, upper), &anchors, &targets, tolerance,|a,b|time_map.distance(a,b))
        {
            delta = snapped;
            drag.snap = Some(target);
        }
    }
    drag.delta = delta;
    drag.timings = drag
        .project
        .selection_drag_preview(&drag.ids, drag.mode, delta);
    context.drag.set(Some(drag));
    true
}

#[cfg(test)]
pub(super) fn magnetic_group_delta(
    raw: f64,
    bounds: (i64, i64),
    anchors: &[u64],
    targets: &[u64],
    tolerance: f64,
) -> Option<(i64, u64)> {
    magnetic_group_delta_with_distance(raw,bounds,anchors,targets,tolerance,|a,b|(a-b).abs())
}

fn magnetic_group_delta_with_distance(
    raw:f64,bounds:(i64,i64),anchors:&[u64],targets:&[u64],tolerance:f64,
    distance_at:impl Fn(f64,f64)->f64,
) -> Option<(i64,u64)> {
    if !raw.is_finite() || !tolerance.is_finite() || tolerance < 0.0 {
        return None;
    }
    let mut best = None;
    let mut distance = f64::INFINITY;
    let mut time_distance = f64::INFINITY;
    for edge in anchors {
        for target in targets {
            let delta = i128::from(*target) - i128::from(*edge);
            let error = distance_at(*target as f64,*edge as f64+raw);
            let actual_error=(delta as f64-raw).abs();
            if delta >= i128::from(bounds.0)
                && delta <= i128::from(bounds.1)
                && error <= tolerance
                && (error < distance || (error==distance && actual_error<time_distance))
            {
                best = Some((delta as i64, *target));
                distance = error;
                time_distance = actual_error;
            }
        }
    }
    best
}
