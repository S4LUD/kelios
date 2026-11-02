use super::*;
use kelios_project::SelectionTransform;

#[path = "selection/gestures.rs"]
mod gestures;
#[path = "selection/actions.rs"]
mod actions;
#[path = "selection/marquee.rs"]
mod marquee;
pub(super) use actions::{SelectionActions,menu_selection_ids,delete_selected};
pub(super) use marquee::{
    begin_marquee, finish_marquee, marquee_active, marquee_rect, move_marquee,
    refresh_marquee_on_scroll,
};
use marquee::{MarqueeDrag, release_marquee_capture};

pub(super) use gestures::{arm, move_pointer};
#[derive(Clone, Copy)]
pub(super) struct RipplePreview(pub Signal<Option<TimelineClipDrag>>);
#[cfg(test)]
use gestures::gesture_ids;
#[cfg(test)]
use gestures::magnetic_group_delta;
#[cfg(test)]
use marquee::{MarqueeBox, marquee_exceeds_threshold, resolve_marquee_selection};

#[derive(Clone, PartialEq)]
struct GroupDrag {
    project: ProjectManifest,
    ids: Vec<String>,
    anchor: String,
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
    primary: Signal<String>,
    drag: Signal<Option<GroupDrag>>,
    marquee: Signal<Option<MarqueeDrag>>,
    suppress_click: Signal<bool>,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    playing: Signal<bool>,
    pub(super) snapping: Signal<bool>,
    pub(super) sentence_guides_expanded:Signal<bool>,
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
    let mut marquee = use_signal(|| None::<MarqueeDrag>);
    let suppress_click = use_signal(|| false);
    let sentence_guides_expanded=use_signal(||!matches!(web_sys::window().and_then(|window|window.local_storage().ok().flatten())
        .and_then(|store|store.get_item("kelios.timeline.sentence-guides").ok().flatten()).as_deref(),Some("collapsed"|"hidden")));
    use_effect(move||{let expanded=sentence_guides_expanded();if let Some(store)=web_sys::window().and_then(|window|window.local_storage().ok().flatten()) {
        let _=store.set_item("kelios.timeline.sentence-guides",if expanded{"expanded"}else{"collapsed"});
    }});
    let mut owner = use_signal(String::new);
    let mut previous_links=use_signal(Vec::<Vec<String>>::new);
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
            if let Some(previous) = marquee.peek().as_ref() {
                release_marquee_capture(previous);
            }
            owner.set(next_owner);
            ids.set(Vec::new());
            drag.set(None);
            marquee.set(None);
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
                vec![chosen.clone()]
            } else {
                Vec::new()
            };
        }
        if previous_links.peek().iter().any(|group|group.contains(&chosen))
            && active.as_ref().is_none_or(|active|!active.project.clips_are_linked(&[chosen.clone()])) {
            next=if selectable.contains(&chosen) {vec![chosen]}else{Vec::new()};
        }
        if let Some(active) = active.as_ref() { next = active.project.expand_linked_ids(&next); }
        let links=active.as_ref().map(|active|active.project.linked_clips.clone()).unwrap_or_default();
        if *previous_links.peek()!=links {previous_links.set(links);}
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
        if let Some(previous) = marquee.peek().as_ref() {
            release_marquee_capture(previous);
        }
    });
    let context = TimelineSelection {
        ids,
        primary,
        drag,
        marquee,
        suppress_click,
        session,
        busy,
        error,
        can_undo,
        can_redo,
        playing,
        snapping,
        sentence_guides_expanded,
        playhead,
        on_select,
    };
    use_context_provider(|| context);
    context
}

#[component]
pub(super) fn LinkControls(#[props(default=false)] menu: bool) -> Element {
    let Some(context) = try_consume_context::<TimelineSelection>() else {return rsx! {};};
    let ids = context.ids.read().clone();
    let linked = context.session.read().as_ref().is_some_and(|active|active.project.clips_are_linked(&ids));
    let disabled = (context.busy)() || editor_commands::editor_edits_pending();
    rsx! {
        if ids.len() > 1 {
            button {r#type:"button",class:if menu {"dropdown-option"}else{"timeline-tool-button"},
                role:if menu {"menuitem"}else{"button"},title:"Link selected clips",aria_label:"Link selected clips",disabled,
                onclick:{let ids=ids.clone();move |_|submit_editor_edit(EditOperation::LinkClips {ids:ids.clone()},context.session,context.busy,context.error,context.can_undo,context.can_redo)},
                lucide_dioxus::Link {size:16} if menu {"Link"}
            }
        }
        if linked {
            button {r#type:"button",class:if menu {"dropdown-option"}else{"timeline-tool-button"},
                role:if menu {"menuitem"}else{"button"},title:"Unlink selected clips",aria_label:"Unlink selected clips",disabled,
                onclick:move |_|submit_editor_edit(EditOperation::UnlinkClips {ids:ids.clone()},context.session,context.busy,context.error,context.can_undo,context.can_redo),
                lucide_dioxus::Unlink {size:16} if menu {"Unlink"}
            }
        }
    }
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

pub(super) fn has_sentence_guides(id:&str)->bool {
    let Some(context)=try_consume_context::<TimelineSelection>() else{return false;};
    context.session.read().as_ref().is_some_and(|session|session.project.tracks.iter().flat_map(|track|&track.clips)
        .any(|clip|clip.id==id && session.project.narration_guides.get(&clip.asset_id).is_some_and(|cues|!cues.is_empty())))
}
pub(super) fn preview(id: &str) -> Option<(u64, u64)> {
    let context = try_consume_context::<TimelineSelection>()?;
    let drag = context.drag.read();
    if let Some(drag) = drag.as_ref().filter(|d| d.active) {return drag.timings
        .iter()
        .find(|item| item.0 == id)
        .map(|(_, start, duration)| (*start, *duration));}
    let ripple=try_consume_context::<RipplePreview>()?;
    let session=context.session.read();let project=&session.as_ref()?.project;
    let ripple_drag=ripple.0.read();
    if ripple_drag.as_ref().is_some_and(|drag|drag.clip_id==id){return None;}
    let positions=editor_timeline_support::timeline_drag_positions(project,ripple_drag.as_ref());
    let start=*positions.get(id)?;
    let duration=project.selection_timing_preview(&[id.to_owned()],kelios_project::SelectionTransform::Move,0).first()?.2;
    Some((start,duration))
}
pub(super) fn consume_click() -> bool {
    let Some(mut context) = try_consume_context::<TimelineSelection>() else {
        return false;
    };
    let value = *context.suppress_click.peek();
    context.suppress_click.set(false);
    value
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

fn resized_edge(mode: SelectionTransform, start: u64, duration: u64) -> Option<(bool, u64, u64)> {
    match mode {
        SelectionTransform::TrimStart => Some((true, start, duration)),
        SelectionTransform::TrimEnd => Some((false, start.saturating_add(duration), duration)),
        SelectionTransform::Move => None,
    }
}

pub(super) fn trim_readout() -> Option<(bool, u64, u64)> {
    let context = try_consume_context::<TimelineSelection>()?;
    let drag = context.drag.read();
    let drag = drag.as_ref().filter(|drag| drag.active)?;
    let (_, start, duration) = drag.timings.iter().find(|(id, ..)| id == &drag.anchor)?;
    resized_edge(drag.mode, *start, *duration)
}

pub(super) fn cancel() {
    let Some(mut context) = try_consume_context::<TimelineSelection>() else {
        return;
    };
    if context.drag.peek().as_ref().is_some_and(|d| d.committing) {
        return;
    }
    let drag = context.drag.peek().clone();
    let marquee = context.marquee.peek().clone();
    context.drag.set(None);
    context.marquee.set(None);
    context.suppress_click.set(false);
    if let Some(drag) = drag {
        if let Some(button) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(&drag.element))
        {
            let _ = button.release_pointer_capture(drag.pointer);
        }
    }
    if let Some(marquee) = marquee {
        release_marquee_capture(&marquee);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn area_selection_fixture() -> ProjectManifest {
        let mut project = ProjectManifest::new("area-selection", 10.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.assets.push(kelios_project::ProjectAsset {
            id: "audio-asset".into(),
            kind: AssetKind::Audio,
            is_element: false,
            generated: false,
            display_name: None,
            relative_path: "assets/audio.wav".into(),
            duration_ticks: 10_000_000,
            waveform: None,
        });
        project.tracks.push(kelios_project::ProjectTrack {
            id: "audio-lane".into(),
            kind: TrackKind::Audio,
            name: "Audio".into(),
            muted: false,
            clips: vec![
                kelios_project::TimelineClip {
                    id: "audio-1".into(),
                    asset_id: "audio-asset".into(),
                    timeline_start_ticks: 1_000_000,
                    duration_ticks: 1_000_000,
                    source_start_ticks: 0,
                    source_duration_ticks: None,
                    speed_milli: 1000,
                    visual: Default::default(),
                    audio: Default::default(),
                    transition_out: None,
                },
                kelios_project::TimelineClip {
                    id: "audio-2".into(),
                    asset_id: "audio-asset".into(),
                    timeline_start_ticks: 4_000_000,
                    duration_ticks: 1_000_000,
                    source_start_ticks: 0,
                    source_duration_ticks: None,
                    speed_milli: 1000,
                    visual: Default::default(),
                    audio: Default::default(),
                    transition_out: None,
                },
            ],
        });
        project
            .apply_edit(EditOperation::AddCaption {
                start_ticks: 1_000_000,
                end_ticks: 2_500_000,
                text: "Caption line".into(),
            })
            .unwrap();
        project
    }

    #[test]
    fn marquee_box_normalizes_reverse_drags_and_checks_clip_intersection() {
        let rect = MarqueeBox::from_points(240.0, 180.0, 80.0, 60.0).unwrap();
        assert_eq!(
            rect,
            MarqueeBox {
                left: 80.0,
                top: 60.0,
                width: 160.0,
                height: 120.0,
            }
        );
        assert!(rect.intersects(40.0, 70.0, 95.0, 110.0));
        assert!(rect.intersects(120.0, 80.0, 200.0, 150.0));
        assert!(!rect.intersects(10.0, 10.0, 79.0, 50.0));
        assert!(!rect.intersects(250.0, 60.0, 310.0, 120.0));
        assert!(!rect.intersects(100.0, 70.0, 100.0, 110.0));
        assert!(MarqueeBox::from_points(f64::NAN, 0.0, 10.0, 10.0).is_none());
    }

    #[test]
    fn marquee_drag_requires_four_pixel_movement_before_activating() {
        assert!(!marquee_exceeds_threshold(100.0, 100.0, 102.0, 103.0));
        assert!(marquee_exceeds_threshold(100.0, 100.0, 104.0, 100.0));
        assert!(marquee_exceeds_threshold(100.0, 100.0, 100.0, 96.0));
        assert!(!marquee_exceeds_threshold(100.0, 100.0, f64::NAN, 100.0));
    }

    #[test]
    fn area_selection_replaces_or_adds_tracks_and_expands_linked_groups() {
        let mut project = area_selection_fixture();
        let caption = format!("caption-segment:{}", project.transcripts[0].segments[0].id);
        project
            .apply_edit(EditOperation::LinkClips {
                ids: vec!["audio-1".into(), caption.clone()],
            })
            .unwrap();

        let (selected, primary) = resolve_marquee_selection(
            &project,
            &["audio-1".into()],
            &["audio-2".into()],
            "audio-2",
            false,
        );
        assert_eq!(selected, vec!["audio-1".to_owned(), caption.clone()]);
        assert_eq!(primary, "audio-1");

        let (additive, primary) = resolve_marquee_selection(
            &project,
            &["audio-1".into()],
            &["audio-2".into()],
            "audio-2",
            true,
        );
        assert_eq!(
            additive,
            vec!["audio-1".to_owned(), "audio-2".to_owned(), caption]
        );
        assert_eq!(primary, "audio-1");

        let (empty, primary) =
            resolve_marquee_selection(&project, &[], &["audio-2".into()], "audio-2", false);
        assert!(empty.is_empty());
        assert!(primary.is_empty());
    }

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
