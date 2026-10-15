use super::*;
use kelios_project::SelectionTransform;

#[derive(Clone, PartialEq)]
struct GroupDrag {
    project: ProjectManifest,
    ids: Vec<String>,
    anchor:String,
    mode: SelectionTransform,
    pointer: i32,
    element: String,
    x: f64,
    delta: i64,
    active: bool,
    committing: bool,
    owner: String,
    native: Option<String>,
    revision: Option<EditorRevisionInfo>,
    snap: Option<u64>,
    timings: Vec<(String, u64, u64)>,
}

#[derive(Clone, Copy)]
pub(super) struct TimelineSelection {
    pub ids: Signal<Vec<String>>,
    drag: Signal<Option<GroupDrag>>,
    suppress_click: Signal<bool>,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    playing: Signal<bool>,
    snapping: Signal<bool>,
    playhead: Signal<f64>,
    on_select: EventHandler<String>,
}

pub(super) fn use_selection(
    primary: Signal<String>,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    playing: Signal<bool>,
    snapping: Signal<bool>,
    playhead: Signal<f64>,
    on_select: EventHandler<String>,
) -> TimelineSelection {
    let mut ids = use_signal(Vec::<String>::new);
    let mut drag = use_signal(|| None::<GroupDrag>);
    let suppress_click = use_signal(|| false);
    let mut owner = use_signal(String::new);
    use_effect(move || {
        let active = session.read();
        let next_owner = active
            .as_ref()
            .map(|s| format!("{}:{:?}", s.output_path, s.native_session_id()))
            .unwrap_or_default();
        if *owner.peek() != next_owner {
            if let Some(previous) = drag.peek().as_ref() {
                release_capture(previous);
            }
            owner.set(next_owner);
            ids.set(Vec::new());
            drag.set(None);
        }
        let selectable = active
            .as_ref()
            .map(|s| s.project.selectable_timeline_ids())
            .unwrap_or_default();
        let chosen = primary.read().clone();
        let mut next = ids.peek().clone();
        next.retain(|id| selectable.contains(id));
        if chosen.is_empty() {
            next.clear();
        } else if !next.contains(&chosen) {
            next = if selectable.contains(&chosen) {
                vec![chosen]
            } else {
                Vec::new()
            };
        }
        if next != *ids.peek() {
            ids.set(next);
        }
        if drag.peek().as_ref().is_some_and(|d| {
            !same_owner(d, active.as_ref())
                || (!d.committing && active.as_ref().is_none_or(|s| s.project != d.project))
        }) {
            if let Some(previous) = drag.peek().as_ref() {
                release_capture(previous);
            }
            drag.set(None);
        }
    });
    use_drop(move || {
        if let Some(previous) = drag.peek().as_ref() {
            release_capture(previous);
            if previous.committing {
                let mut busy = busy;
                busy.set(false);
            }
        }
    });
    let context = TimelineSelection {
        ids,
        drag,
        suppress_click,
        session,
        busy,
        error,
        can_undo,
        can_redo,
        playing,
        snapping,
        playhead,
        on_select,
    };
    use_context_provider(|| context);
    context
}

fn same_owner(drag: &GroupDrag, session: Option<&EditorSessionInfo>) -> bool {
    session.is_some_and(|s| {
        s.output_path == drag.owner
            && s.native_session_id() == drag.native
            && s.edit_revision == drag.revision
    })
}

fn release_capture(drag: &GroupDrag) {
    if let Some(button) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(&drag.element))
    {
        let _ = button.release_pointer_capture(drag.pointer);
    }
}

pub(super) fn selected(id: &str) -> bool {
    try_consume_context::<TimelineSelection>()
        .is_some_and(|s| s.ids.read().iter().any(|item| item == id))
}
pub(super) fn preview(id: &str) -> Option<(u64, u64)> {
    let context = try_consume_context::<TimelineSelection>()?;
    let drag = context.drag.read();
    let drag = drag.as_ref().filter(|d| d.active)?;
    drag.timings
        .iter()
        .find(|item| item.0 == id)
        .map(|(_, start, duration)| (*start, *duration))
}
pub(super) fn consume_click() -> bool {
    let Some(mut context) = try_consume_context::<TimelineSelection>() else {
        return false;
    };
    let value = *context.suppress_click.peek();
    context.suppress_click.set(false);
    value
}

/// Ctrl-click only toggles selection. Single edge resizes and presses
/// on a selected group share a horizontal gesture and pending-save preview.
pub(super) fn arm(id: &str, element: &str, event: &PointerEvent, mode: SelectionTransform) -> bool {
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
        let (next, primary) = toggle_selection(context.ids.peek().clone(), id);
        context.ids.set(next);
        context.on_select.call(primary);
        context.suppress_click.set(true);
        return true;
    }
    let Some(ids)=gesture_ids(context.ids.peek().clone(),id,mode) else {return false;};
    if ids!=*context.ids.peek() {context.ids.set(ids.clone());context.on_select.call(id.to_owned());}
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
    if let Some(mut actions) = try_consume_context::<element_editor::ElementActionContext>() {
        actions.menu.set(None);
        actions.settings_open.set(false);
    }
    let native = active.native_session_id();
    context.drag.set(Some(GroupDrag {
        project: active.project,
        ids,
        anchor:id.to_owned(),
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
fn gesture_ids(selected:Vec<String>,id:&str,mode:SelectionTransform)->Option<Vec<String>> {
    if selected.len()>1 && selected.iter().any(|item|item==id) {return Some(selected);}
    if mode!=SelectionTransform::Move {return Some(vec![id.to_owned()]);}
    None
}

pub(super) fn move_pointer(event: &PointerEvent) -> bool {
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
    let raw = dx / width * drag.project.duration_ticks.max(1) as f64;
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
        let tolerance = 8.0 / width * drag.project.duration_ticks.max(1) as f64;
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
            magnetic_group_delta(raw, (lower, upper), &anchors, &targets, tolerance)
        {
            delta = snapped;
            drag.snap = Some(target);
        }
    }
    drag.delta = delta;
    drag.timings = drag
        .project
        .selection_timing_preview(&drag.ids, drag.mode, delta);
    context.drag.set(Some(drag));
    true
}

pub(super) fn finish(event: &PointerEvent, commit: bool) -> bool {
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
    let save = commit
        && drag.active
        && drag.delta != 0
        && same_owner(&drag, context.session.peek().as_ref())
        && context
            .session
            .peek()
            .as_ref()
            .is_some_and(|s| s.project == drag.project)
        && !(context.busy)();
    drag.committing = save;
    context
        .drag
        .set(if save { Some(drag.clone()) } else { None });
    if let Some(button) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(&drag.element))
    {
        let _ = button.release_pointer_capture(drag.pointer);
    }
    context.suppress_click.set(commit && drag.active);
    if save {
        context.busy.set(true);
        context.error.set(String::new());
        spawn(async move {
            let _transaction = wait_for_editor_edits().await;
            let result=async {
                let current=serde_wasm_bindgen::from_value::<Option<EditorSessionInfo>>(invoke("get_editor_session",JsValue::NULL).await)
                    .map_err(|_|"Could not check the current project.".to_owned())?
                    .ok_or_else(||"Open the project again before moving these clips.".to_owned())?;
                if current.output_path!=drag.owner || current.native_session_id()!=drag.native || current.project!=drag.project {
                    return Err("The project changed. Select the clips and try again.".to_owned());
                }
                let args=serde_wasm_bindgen::to_value(&serde_json::json!({
                    "operation":EditOperation::TransformSelection {ids:drag.ids,mode:drag.mode,delta_ticks:drag.delta},
                    "expectedOutputPath":drag.owner,"expectedSessionId":drag.native,"expectedRevision":current.edit_revision,
                })).map_err(|_|"Could not prepare this edit.".to_owned())?;
                let response=serde_wasm_bindgen::from_value::<EditorEditResp>(invoke("apply_editor_edit",args).await)
                    .map_err(|_|"Could not save these changes.".to_owned())?;
                if !response.ok {return Err(response.error.unwrap_or_else(||"Could not move or resize these clips.".to_owned()));}
                response.data.ok_or_else(||"Could not read the updated project.".to_owned())
            }.await;
            if context.session.peek().as_ref().is_some_and(|s| {
                s.output_path == drag.owner && s.native_session_id() == drag.native
            }) {
                match result {
                    Ok(result) => {
                        if let Some(active) = context.session.write().as_mut() {
                            active.project = result.project;
                        }
                        context.can_undo.set(result.can_undo);
                        context.can_redo.set(result.can_redo);
                        next_animation_frame().await;
                        seek_editor_media_to_timeline((context.playhead)(), false);
                    }
                    Err(error) => context.error.set(error),
                }
            }
            context.drag.set(None);
            context.busy.set(false);
        });
    }
    event.stop_propagation();
    true
}

pub(super) fn snap_target() -> Option<u64> {
    try_consume_context::<TimelineSelection>()?
        .drag
        .read()
        .as_ref()
        .and_then(|d| d.snap)
}

fn resized_edge(mode:SelectionTransform,start:u64,duration:u64)->Option<(bool,u64,u64)> {
    match mode {
        SelectionTransform::TrimStart=>Some((true,start,duration)),
        SelectionTransform::TrimEnd=>Some((false,start.saturating_add(duration),duration)),
        SelectionTransform::Move=>None,
    }
}

pub(super) fn trim_readout()->Option<(bool,u64,u64)> {
    let context=try_consume_context::<TimelineSelection>()?;
    let drag=context.drag.read();
    let drag=drag.as_ref().filter(|drag|drag.active)?;
    let (_,start,duration)=drag.timings.iter().find(|(id,..)|id==&drag.anchor)?;
    resized_edge(drag.mode,*start,*duration)
}

pub(super) fn cancel() {
    let Some(mut context) = try_consume_context::<TimelineSelection>() else {
        return;
    };
    if context.drag.peek().as_ref().is_some_and(|d| d.committing) {
        return;
    }
    let drag = context.drag.peek().clone();
    context.drag.set(None);
    context.suppress_click.set(false);
    if let Some(drag) = drag {
        if let Some(button) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(&drag.element))
        {
            let _ = button.release_pointer_capture(drag.pointer);
        }
    }
    context.ids.set(Vec::new());
    context.on_select.call(String::new());
}

fn toggle_selection(mut selected: Vec<String>, id: &str) -> (Vec<String>, String) {
    if let Some(index) = selected.iter().position(|item| item == id) {
        selected.remove(index);
    } else if selected.len() < 512 {
        selected.push(id.to_owned());
    }
    let primary = if selected.iter().any(|item| item == id) {
        id.to_owned()
    } else {
        selected.last().cloned().unwrap_or_default()
    };
    (selected, primary)
}

fn magnetic_group_delta(
    raw: f64,
    bounds: (i64, i64),
    anchors: &[u64],
    targets: &[u64],
    tolerance: f64,
) -> Option<(i64, u64)> {
    if !raw.is_finite() || !tolerance.is_finite() || tolerance < 0.0 {
        return None;
    }
    let mut best = None;
    let mut distance = f64::INFINITY;
    for edge in anchors {
        for target in targets {
            let delta = i128::from(*target) - i128::from(*edge);
            let error = (delta as f64 - raw).abs();
            if delta >= i128::from(bounds.0)
                && delta <= i128::from(bounds.1)
                && error <= tolerance
                && error < distance
            {
                best = Some((delta as i64, *target));
                distance = error;
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_readout_uses_the_actual_edge_and_length_without_snapping() {
        assert_eq!(resized_edge(SelectionTransform::TrimStart,1_234_567,2_345_678),Some((true,1_234_567,2_345_678)));
        assert_eq!(resized_edge(SelectionTransform::TrimEnd,1_234_567,2_345_678),Some((false,3_580_245,2_345_678)));
        assert_eq!(resized_edge(SelectionTransform::Move,1,2),None);
    }

    #[test]
    fn single_edge_resizes_use_the_pending_save_gesture_without_changing_moves() {
        for mode in [SelectionTransform::TrimStart,SelectionTransform::TrimEnd] {
            assert_eq!(gesture_ids(Vec::new(),"caption-segment:a",mode),Some(vec!["caption-segment:a".into()]));
        }
        for mode in [SelectionTransform::TrimStart,SelectionTransform::TrimEnd] {
            assert_eq!(gesture_ids(vec!["other".into()],"audio",mode),Some(vec!["audio".into()]));
        }
        assert_eq!(gesture_ids(vec!["audio".into()],"audio",SelectionTransform::Move),None);
        assert_eq!(gesture_ids(vec!["caption-segment:a".into()],"caption-segment:a",SelectionTransform::Move),None);
        assert_eq!(gesture_ids(vec!["element".into()],"element",SelectionTransform::Move),None);
        assert_eq!(gesture_ids(vec!["audio".into(),"caption-segment:a".into()],"audio",SelectionTransform::TrimEnd),Some(vec!["audio".into(),"caption-segment:a".into()]));
    }
    #[test]
    fn ctrl_click_adds_and_removes_without_losing_the_other_clips() {
        let (selected, primary) = toggle_selection(vec!["a".into()], "b");
        assert_eq!(selected, vec!["a", "b"]);
        assert_eq!(primary, "b");
        let (selected, primary) = toggle_selection(selected, "b");
        assert_eq!(selected, vec!["a"]);
        assert_eq!(primary, "a");
        let (selected, primary) = toggle_selection(selected, "a");
        assert!(selected.is_empty());
        assert!(primary.is_empty());
    }
    #[test]
    fn ctrl_selection_has_a_bounded_size_but_can_still_remove_items() {
        let selected = (0..512).map(|index| index.to_string()).collect::<Vec<_>>();
        let (next, primary) = toggle_selection(selected.clone(), "new");
        assert_eq!(next, selected);
        assert_eq!(primary, "511");
        let (next, _) = toggle_selection(next, "0");
        assert_eq!(next.len(), 511);
    }
    #[test]
    fn any_selected_edge_can_snap_the_entire_group_by_one_delta() {
        assert_eq!(
            magnetic_group_delta(97.0, (-500, 500), &[100, 200, 400, 600], &[700], 8.0),
            Some((100, 700))
        );
        assert_eq!(
            magnetic_group_delta(-97.0, (-500, 500), &[100, 200], &[0], 8.0),
            Some((-100, 0))
        );
    }
    #[test]
    fn snapping_never_overrides_group_limits_or_screen_tolerance() {
        assert_eq!(
            magnetic_group_delta(97.0, (-500, 99), &[600], &[700], 8.0),
            None
        );
        assert_eq!(
            magnetic_group_delta(90.0, (-500, 500), &[600], &[700], 8.0),
            None
        );
        assert_eq!(
            magnetic_group_delta(f64::NAN, (-500, 500), &[600], &[700], 8.0),
            None
        );
        assert_eq!(
            magnetic_group_delta(97.0, (-500, 500), &[600], &[700], 2.0),
            None
        );
    }
}
