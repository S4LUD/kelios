use super::editor_timeline_support::*;
use super::editor_timeline_tracks::TimelineTracks;
use super::*;
use lucide_dioxus::Magnet;

#[derive(Clone, Copy, Default)]
struct TrackDensityPreference {
    restored: Option<bool>,
    maximized: Option<bool>,
}
impl TrackDensityPreference {
    fn compact(self, maximized: bool) -> bool {
        if maximized { self.maximized.unwrap_or(false) } else { self.restored.unwrap_or(true) }
    }
    fn toggle(&mut self, maximized: bool) {
        let next = !self.compact(maximized);
        if maximized { self.maximized = Some(next); } else { self.restored = Some(next); }
    }
}

#[cfg(test)]
mod density_tests {
    use super::*;
    #[test]
    fn defaults_follow_window_state_and_manual_choices_are_independent() {
        let mut preference=TrackDensityPreference::default();
        assert!(preference.compact(false));
        assert!(!preference.compact(true));
        preference.toggle(false);
        assert!(!preference.compact(false));
        assert!(!preference.compact(true));
        preference.toggle(true);
        assert!(preference.compact(true));
        assert!(!preference.compact(false));
        preference.toggle(false);
        assert!(preference.compact(false));
        assert!(preference.compact(true));
    }
}

// Keep keyboard navigation inside the focused workspace, not the hidden drawers.
fn trap_expanded_timeline_focus(backwards: bool) -> bool {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else { return false; };
    let Some(root) = document.get_element_by_id("editor-timeline") else { return false; };
    let Ok(nodes) = root.query_selector_all("button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex]:not([tabindex='-1'])") else { return false; };
    let controls: Vec<web_sys::HtmlElement> = (0..nodes.length()).filter_map(|index| {
        let element = nodes.item(index)?.dyn_into::<web_sys::HtmlElement>().ok()?;
        let rect = element.get_bounding_client_rect();
        if element.tab_index() < 0 || rect.width() <= 0.0 || rect.height() <= 0.0
            || element.closest("[inert], [hidden]").ok().flatten().is_some() { return None; }
        Some(element)
    }).collect();
    let active = document.active_element();
    let index = controls.iter().position(|element| active.as_ref().is_some_and(|active| element.is_same_node(Some(active))));
    let target = match index {
        None => if backwards { controls.last() } else { controls.first() },
        Some(0) if backwards => controls.last(),
        Some(index) if !backwards && index + 1 == controls.len() => controls.first(),
        _ => return false,
    };
    if let Some(target) = target { let _ = target.focus(); }
    else if let Ok(root) = root.dyn_into::<web_sys::HtmlElement>() { let _ = root.focus(); }
    true
}

#[component]
pub(super) fn TimelineView(
    mut timeline_expanded: Signal<bool>,
    project: ProjectManifest,
    asset_paths: Vec<EditorAssetPath>,
    selected_clip: String,
    on_select: EventHandler<String>,
    playing: Signal<bool>,
    playhead_seconds: Signal<f64>,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    selected_clip_signal: Signal<String>,
) -> Element {
    let playing = playing;
    let playhead_seconds = playhead_seconds;
    let mut scrubbing = use_signal(|| false);
    let mut resume_after_scrub = use_signal(|| false);
    let dragging_clip = use_signal(|| None::<TimelineClipDrag>);
    let mut magnetic_snapping = use_signal(|| true);
    let mut timeline_minimized = use_signal(|| false);
    let mut window_maximized=use_signal(|| {
        #[cfg(target_arch="wasm32")]
        { web_sys::window().and_then(|w|w.document()).and_then(|d|d.document_element())
            .and_then(|root|root.get_attribute("data-window-maximized")).as_deref()==Some("true") }
        #[cfg(not(target_arch="wasm32"))]
        { false }
    });
    let mut density_preference=use_signal(TrackDensityPreference::default);
    let compact=density_preference().compact(window_maximized());
    let mut layout_watcher=use_signal(||None::<document::Eval>);
    use_future(move ||async move {
        let mut watcher=document::eval(include_str!("../../../../assets/editor-window-layout.js"));
        layout_watcher.set(Some(watcher));
        while let Ok(maximized)=watcher.recv::<bool>().await {
            if *window_maximized.peek()!=maximized {window_maximized.set(maximized);}
        }
    });
    use_drop(move || {if let Some(watcher)=*layout_watcher.peek(){let _=watcher.send(true);}});
    let mut selection=timeline_selection::use_selection(selected_clip_signal,session,busy,error,can_undo,can_redo,playing,magnetic_snapping,playhead_seconds,on_select);
    let mut narration_feedback=use_context::<narration_creator::NarrationFeedback>();
    use_effect(move || {
        let Some((owner,ids))=(narration_feedback.reveal)() else {return;};
        let active=session.read();
        let Some(active)=active.as_ref().filter(|active|active.output_path==owner) else {
            narration_feedback.reveal.set(None);return;
        };
        let selectable=active.project.selectable_timeline_ids();
        if ids.is_empty() || !ids.iter().all(|id|selectable.contains(id)) {narration_feedback.reveal.set(None);return;}
        let first=ids[0].clone();
        timeline_minimized.set(false);
        selection.ids.set(ids.into_iter().take(512).collect());
        let mut primary=selected_clip_signal;
        primary.set(first.clone());
        narration_feedback.reveal.set(None);
        let target=serde_json::to_string(&timeline_clip_element_id(&first)).unwrap_or_default();
        let _=document::eval(&format!("requestAnimationFrame(()=>requestAnimationFrame(()=>{{const clip=document.getElementById({target});if(clip)clip.scrollIntoView({{block:'nearest',inline:'nearest',behavior:'instant'}});}}));"));
    });
    let on_select=use_callback(move |id:String| {
        if id.is_empty() {selection.ids.set(Vec::new());}
        else if !selection.ids.peek().contains(&id) {
            let allowed=session.peek().as_ref().is_some_and(|s|s.project.selectable_timeline_ids().contains(&id));
            selection.ids.set(if allowed {vec![id.clone()]}else{Vec::new()});
        }
        on_select.call(id);
    });
    let zoom_index = use_signal(|| 0usize);
    let timeline_scroll_left = use_signal(|| 0.0f64);
    let timeline_viewport_width = use_signal(|| 820.0f64);
    let timeline_scroll_width = use_signal(|| 820.0f64);
    let mut previous_expanded=use_signal(||false);
    use_effect(move || {
        let expanded=timeline_expanded();
        if *previous_expanded.peek()==expanded{return;}
        previous_expanded.set(expanded);
        spawn(async move {
            next_animation_frame().await;
            if timeline_expanded()!=expanded{return;}
            if let Some(button)=web_sys::window().and_then(|w|w.document()).and_then(|d|d.get_element_by_id("timeline-expand-toggle")).and_then(|e|e.dyn_into::<web_sys::HtmlElement>().ok()){let _=button.focus();}
            sync_editor_timeline_scroll_metrics(timeline_scroll_left,timeline_viewport_width,timeline_scroll_width);
        });
    });
    let mut speed_menu_open = use_signal(|| false);
    let speed_busy = use_signal(|| false);
    use_future(move || async move {
        next_animation_frame().await;
        sync_editor_timeline_scroll_metrics(
            timeline_scroll_left,
            timeline_viewport_width,
            timeline_scroll_width,
        );
    });
    let ticks_per_second = project.timebase.ticks_per_second;
    let frame_rate_numerator = project.frame_rate.numerator;
    let frame_rate_denominator = project.frame_rate.denominator;
    let duration = project.duration_ticks.max(1);
    let duration_seconds = duration as f64 / f64::from(ticks_per_second.max(1));
    let current_seconds = playhead_seconds().clamp(0.0, duration_seconds);
    let playhead_percent = if duration_seconds > 0.0 {
        current_seconds * 100.0 / duration_seconds
    } else {
        0.0
    };
    let snapped_playhead_seconds = snap_timeline_seconds(
        current_seconds,
        duration_seconds,
        frame_rate_numerator,
        frame_rate_denominator,
    );
    let snapped_playhead_ticks = (snapped_playhead_seconds * f64::from(ticks_per_second.max(1)))
        .round()
        .clamp(0.0, duration as f64) as u64;
    let split_target = project
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter())
        .find(|clip| clip.id == selected_clip);
    let can_split = split_target.is_some_and(|clip| {
        snapped_playhead_ticks > clip.timeline_start_ticks
            && snapped_playhead_ticks
                < clip
                    .timeline_start_ticks
                    .saturating_add(clip.duration_ticks)
    });
    let split_clip_id = split_target.map(|clip| clip.id.clone()).unwrap_or_default();
    let selection_count=selection.ids.read().len();
    let can_split=can_split && selection_count<=1;
    let video_track = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Screen)
        .filter(|track| {
            track.clips.iter().any(|clip| {
                project
                    .assets
                    .iter()
                    .any(|asset| asset.id == clip.asset_id && asset.kind == AssetKind::Video)
            })
        });
    let video_track_id = video_track.map(|track| track.id.clone());
    let track_speed = video_track.and_then(|track| {
        let mut speeds = track
            .clips
            .iter()
            .filter(|clip| {
                project
                    .assets
                    .iter()
                    .any(|asset| asset.id == clip.asset_id && asset.kind == AssetKind::Video)
            })
            .map(|clip| clip.speed_milli);
        let first = speeds.next()?;
        speeds.all(|speed| speed == first).then_some(first)
    });
    let can_delete_selected = project
        .tracks
        .iter()
        .any(|track| track.clips.iter().any(|clip| clip.id == selected_clip))
        || project.transcripts.iter().flat_map(|t|&t.segments).any(|s|format!("caption-segment:{}",s.id)==selected_clip);
    let delete_clip_id = selected_clip.clone();
    let can_delete_selected=can_delete_selected && selection_count<=1;
    let drag_snapshot = dragging_clip.read().clone().filter(|drag| drag.active);
    let trim_readout=timeline_selection::trim_readout().or_else(||drag_snapshot.as_ref().and_then(|drag|match drag.kind {
        TimelineClipDragKind::TrimStart=>Some((true,drag.proposed_start_ticks,drag.proposed_duration_ticks)),
        TimelineClipDragKind::TrimEnd=>Some((false,drag.proposed_start_ticks.saturating_add(drag.proposed_duration_ticks),drag.proposed_duration_ticks)),
        TimelineClipDragKind::Move=>None,
    }));
    let drag_positions = timeline_drag_positions(&project, drag_snapshot.as_ref());
    let zoom = TIMELINE_ZOOM_LEVELS[zoom_index().min(TIMELINE_ZOOM_LEVELS.len() - 1)];
    let timeline_width_percent = zoom * 100.0;
    let viewport_pixels = timeline_viewport_width().max(320.0);
    // The fixed track rails (52px + 44px) and the grid's 12px side padding.
    const TIMELINE_FIXED_RAILS: f64 = 120.0;
    let content_viewport_pixels = (viewport_pixels - TIMELINE_FIXED_RAILS).max(1.0);
    let content_pixels =
        (timeline_scroll_width() - TIMELINE_FIXED_RAILS).max(content_viewport_pixels * zoom);
    let visible_start_seconds =
        (timeline_scroll_left() / content_pixels * duration_seconds).clamp(0.0, duration_seconds);
    let visible_end_seconds = ((timeline_scroll_left() + content_viewport_pixels) / content_pixels
        * duration_seconds)
        .clamp(visible_start_seconds, duration_seconds);
    let ruler_interval = nice_timeline_interval(duration_seconds * 90.0 / content_pixels);
    let first_tick = ((visible_start_seconds / ruler_interval).floor() as i64 - 1).max(0) as u64;
    let last_tick = ((visible_end_seconds / ruler_interval).ceil() as u64 + 1)
        .min((duration_seconds / ruler_interval).ceil() as u64);
    let show_milliseconds = ruler_interval < 1.0;
    let mut ruler_ticks = Vec::with_capacity((last_tick.saturating_sub(first_tick) + 1) as usize);
    for tick in first_tick..=last_tick {
        let seconds = (tick as f64 * ruler_interval).min(duration_seconds);
        let left = seconds * 100.0 / duration_seconds.max(f64::EPSILON);
        let class = if left <= f64::EPSILON {
            "timeline-ruler-tick start"
        } else if left >= 100.0 - f64::EPSILON {
            "timeline-ruler-tick end"
        } else {
            "timeline-ruler-tick"
        };
        ruler_ticks.push((
            tick,
            left,
            fmt_timeline_time(seconds, show_milliseconds),
            class,
        ));
    }
    // A non-integral duration creates a final exact-duration label shortly
    // after the last regular tick. At low zoom, keep the useful end label and
    // remove its neighbour when the two labels cannot fit without overlap.
    if ruler_ticks.len() >= 2 {
        let minimum_end_label_gap = 76.0 * 100.0 / content_pixels.max(1.0);
        let last_index = ruler_ticks.len() - 1;
        if ruler_ticks[last_index].1 - ruler_ticks[last_index - 1].1 < minimum_end_label_gap {
            ruler_ticks.remove(last_index - 1);
        }
    }
    let ruler_step_percent = ruler_interval * 100.0 / duration_seconds.max(f64::EPSILON);

    rsx! {
        section { class: format!(
                "editor-timeline{}{}{}{}",
                if timeline_expanded() { " expanded" } else { "" },
                if speed_menu_open() { " menu-open" } else { "" },
                if timeline_minimized() { " minimized" } else { "" },
                if compact {" compact"}else{""},
            ),
            id: "editor-timeline",
            role:if timeline_expanded(){"dialog"}else{"region"},
            aria_modal:timeline_expanded().then_some("true"),
            aria_label:if timeline_expanded(){"Expanded timeline"}else{"Timeline"},
            tabindex:"-1",
            style: "--playhead-position: {playhead_percent:.5}%;",
            ontransitionend:move |_| {
                sync_editor_timeline_scroll_metrics(timeline_scroll_left,timeline_viewport_width,timeline_scroll_width);
                position_editor_camera_overlay();
            },
            onclick: move |_| on_select.call(String::new()),
            onkeydown:move |event| {
                if event.key()==Key::Escape {
                    event.stop_propagation();timeline_selection::cancel();
                    if timeline_expanded(){event.prevent_default();let transition=capture_editor_layout_transition("#editor-timeline");speed_menu_open.set(false);timeline_expanded.set(false);animate_editor_layout_transition(transition);}
                }else if timeline_expanded() && event.key()==Key::Tab && trap_expanded_timeline_focus(event.modifiers().shift()) {event.prevent_default();event.stop_propagation();}
            },
            div {
                class: "panel-heading timeline-heading",
                onclick: move |event| event.stop_propagation(),
                div { class: "timeline-toolbar-group timeline-toolbar-start",
                    if selection_count>1 {
                        span {class:"timeline-selection-count",role:"status",title:"Drag a selected clip to move the group, or drag an edge to resize. Ctrl-click to change the selection. Escape clears it.","{selection_count} selected"}
                    }
                    button {
                        class: "timeline-tool-button",
                        title: "Undo",
                        aria_label: "Undo last edit",
                        disabled: busy() || !can_undo(),
                        onclick: move |_| submit_editor_history_action(
                            "undo_editor_edit", session, busy, error, can_undo, can_redo,
                            selected_clip_signal,
                        ),
                        Undo2 { size: 17, stroke_width: 2 }
                    }
                    button {
                        class: "timeline-tool-button",
                        title: "Redo",
                        aria_label: "Redo last undone edit",
                        disabled: busy() || !can_redo(),
                        onclick: move |_| submit_editor_history_action(
                            "redo_editor_edit", session, busy, error, can_undo, can_redo,
                            selected_clip_signal,
                        ),
                        Redo2 { size: 17, stroke_width: 2 }
                    }
                    button {
                        class: "timeline-tool-button timeline-delete-button",
                        title: if selected_clip.is_empty() {
                            "Select a clip to split"
                        } else if !can_split {
                            "Move the playhead inside the selected clip"
                        } else {
                            "Split selected clip at playhead"
                        },
                        aria_label: "Split selected clip at playhead",
                        disabled: busy() || !can_split,
                        onclick: move |_| {
                            let mut playing = playing;
                            playing.set(false);
                            if let Some(media) = editor_preview_media() {
                                let _ = media.pause();
                            }
                            seek_editor_media_to_timeline(snapped_playhead_seconds, false);
                            submit_editor_edit(
                                EditOperation::Split {
                                    clip_id: split_clip_id.clone(),
                                    timeline_ticks: snapped_playhead_ticks,
                                },
                                session, busy, error, can_undo, can_redo,
                            );
                        },
                        Scissors { size: 17, stroke_width: 2 }
                    }
                    button {
                        class:if magnetic_snapping() {"timeline-tool-button timeline-magnet active"}else{"timeline-tool-button timeline-magnet"},
                        title:"Magnetic snapping (hold Alt while dragging to bypass)",
                        aria_label:"Magnetic snapping", aria_pressed:magnetic_snapping(),
                        onclick:move |_|magnetic_snapping.set(!magnetic_snapping()),
                        Magnet {size:17,stroke_width:2}
                    }
                    div { class: "timeline-more-wrap",
                        onkeydown:move |event|{if event.key()==Key::Escape {speed_menu_open.set(false);}},
                        button {
                            class: "timeline-tool-button timeline-speed-control",
                            title: "Video track speed",
                            aria_label: "Video track speed",
                            aria_expanded: speed_menu_open(),
                            disabled: busy() || speed_busy() || video_track_id.is_none(),
                            onclick: move |_| speed_menu_open.set(!speed_menu_open()),
                            CircleGauge { size: 18, stroke_width: 2 }
                        }
                        if speed_menu_open() && let Some(track_id) = video_track_id.as_ref() {
                            button {
                                class: "timeline-menu-dismiss",
                                aria_label: "Close speed menu",
                                onclick: move |_| speed_menu_open.set(false)
                            }
                            TrackSpeedPicker {
                                value:track_speed,
                                disabled:busy()||speed_busy(),
                                on_select: {
                                    let speed_track_id=track_id.clone();
                                    move |speed_milli| {
                                        if busy()||speed_busy(){return;}
                                        if track_speed!=Some(speed_milli){
                                            submit_editor_track_speed_edit(
                                                speed_track_id.clone(), speed_milli,
                                                session, speed_busy, error, can_undo, can_redo,
                                                playing, playhead_seconds,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "editor-preview-transport", aria_label: "Preview playback controls",
                    button {
                        class: "editor-transport-button",
                        title: "Back 10 seconds",
                        aria_label: "Back 10 seconds",
                        disabled: !project.has_timeline_content(),
                        onclick: move |_| seek_editor_preview(
                            -10.0, duration_seconds, playhead_seconds, playing,
                        ),
                        Rewind { size: 18, stroke_width: 2 }
                    }
                    button {
                        class: "editor-transport-button editor-transport-play",
                        disabled: !project.has_timeline_content(),
                        title: if playing() { "Pause" } else { "Play" },
                        aria_label: if playing() { "Pause preview" } else { "Play preview" },
                        onclick: move |_| toggle_editor_preview(playing, playhead_seconds),
                        if playing() {
                            Pause { class: "editor-pause-icon", size: 20, stroke_width: 2 }
                        } else {
                            Play { class: "editor-play-icon", size: 20, stroke_width: 2 }
                        }
                    }
                    button {
                        class: "editor-transport-button",
                        title: "Forward 10 seconds",
                        aria_label: "Forward 10 seconds",
                        disabled: !project.has_timeline_content(),
                        onclick: move |_| seek_editor_preview(
                            10.0, duration_seconds, playhead_seconds, playing,
                        ),
                        FastForward { size: 18, stroke_width: 2 }
                    }
                }
                div { class: "timeline-toolbar-group timeline-toolbar-end",
                    button {r#type:"button",class:"timeline-density-toggle",
                        title:if compact {"Switch to normal track layout"}else{"Switch to compact track layout"},
                        aria_label:"Compact tracks",aria_pressed:compact,
                        onclick:move |_| {density_preference.with_mut(|preference|preference.toggle(window_maximized()));},
                        span {"Compact tracks"}
                        span {class:"timeline-density-switch",aria_hidden:"true"}
                    }
                    if let Some((start,edge,length))=trim_readout {
                        span {class:"timeline-duration timeline-trim-time",role:"status",aria_live:"off",
                            {format!("{} {} · Length {}",if start {"Start"}else{"End"},fmt_timeline_time(edge as f64/f64::from(ticks_per_second),true),fmt_timeline_time(length as f64/f64::from(ticks_per_second),true))}
                        }
                    } else {
                    span { class: "timeline-duration", "data-editor-playback-clock": "true", "data-clock-milliseconds": show_milliseconds.to_string(),
                        {format!(
                            "{} / {}",
                            fmt_timeline_time(current_seconds, show_milliseconds),
                            fmt_timeline_time(duration_seconds, show_milliseconds)
                        )}
                    }
                    }
                    div { class: "timeline-zoom-control", aria_label: "Timeline zoom",
                        button {
                            class: "timeline-tool-button",
                            title: "Zoom out timeline",
                            aria_label: "Zoom out timeline",
                            disabled: zoom_index() == 0,
                            onclick: move |_| set_editor_timeline_zoom(
                                zoom_index,
                                zoom_index().saturating_sub(1),
                                playhead_percent / 100.0,
                                timeline_scroll_left,
                                timeline_viewport_width,
                                timeline_scroll_width,
                            ),
                            Minus { size: 16, stroke_width: 2 }
                        }
                        button {
                            class: "timeline-zoom-value",
                            title: "Fit timeline to window",
                            aria_label: "Fit timeline to window",
                            onclick: move |_| set_editor_timeline_zoom(
                                zoom_index,
                                0,
                                playhead_percent / 100.0,
                                timeline_scroll_left,
                                timeline_viewport_width,
                                timeline_scroll_width,
                            ),
                            {format!("{zoom:.0}×")}
                        }
                        button {
                            class: "timeline-tool-button",
                            title: "Zoom in timeline",
                            aria_label: "Zoom in timeline",
                            disabled: zoom_index() + 1 >= TIMELINE_ZOOM_LEVELS.len(),
                            onclick: move |_| set_editor_timeline_zoom(
                                zoom_index,
                                (zoom_index() + 1).min(TIMELINE_ZOOM_LEVELS.len() - 1),
                                playhead_percent / 100.0,
                                timeline_scroll_left,
                                timeline_viewport_width,
                                timeline_scroll_width,
                            ),
                            Plus { size: 16, stroke_width: 2 }
                        }
                    }
                    button {
                        class: "timeline-tool-button",
                        title: if selected_clip.is_empty() {
                            "Select a clip to delete"
                        } else {
                            "Delete selected clip"
                        },
                        aria_label: "Delete selected clip",
                        disabled: busy() || !can_delete_selected,
                        onclick: move |_| {
                            if delete_clip_id.is_empty() {
                                return;
                            }
                            submit_editor_edit(
                                if let Some(id)=delete_clip_id.strip_prefix("caption-segment:") {
                                    EditOperation::RemoveCaption{segment_id:id.to_owned()}
                                } else {EditOperation::DeleteClip {
                                    clip_id: delete_clip_id.clone(),
                                }},
                                session, busy, error, can_undo, can_redo,
                            );
                            let mut selected_clip_signal = selected_clip_signal;
                            selected_clip_signal.set(String::new());
                        },
                        Trash { size: 17, stroke_width: 2 }
                    }
                    button {
                        class:"timeline-tool-button",
                        title:if timeline_minimized(){"Restore tracks"}else{"Minimize tracks"},
                        aria_label:if timeline_minimized(){"Restore tracks"}else{"Minimize tracks"},
                        aria_pressed:timeline_minimized(),
                        onclick:move |_| {
                            let transition = if timeline_expanded() { capture_editor_layout_transition("#editor-timeline") } else { None };
                            speed_menu_open.set(false);timeline_expanded.set(false);timeline_minimized.toggle();
                            animate_editor_layout_transition(transition);
                            spawn(async move {next_animation_frame().await;sync_editor_timeline_scroll_metrics(timeline_scroll_left,timeline_viewport_width,timeline_scroll_width);position_editor_assistant_panel();});
                        },
                        if timeline_minimized(){ChevronUp {size:17,stroke_width:2}}else{Minus {size:17,stroke_width:2}}
                    }
                    button {
                        class: "timeline-tool-button",
                        title: if timeline_expanded() { "Restore editor layout" } else { "Expand timeline" },
                        id:"timeline-expand-toggle",
                        aria_label: if timeline_expanded() { "Restore editor layout" } else { "Expand timeline" },
                        aria_pressed: timeline_expanded(),
                        onclick: move |_| {
                            let transition = capture_editor_layout_transition("#editor-timeline");
                            speed_menu_open.set(false);
                            let next = !timeline_expanded();
                            timeline_minimized.set(false);
                            timeline_expanded.set(next);
                            animate_editor_layout_transition(transition);
                            spawn(async move {
                                next_animation_frame().await;
                                sync_editor_timeline_scroll_metrics(
                                    timeline_scroll_left,
                                    timeline_viewport_width,
                                    timeline_scroll_width,
                                );
                            });
                        },
                        if timeline_expanded() {
                            Minimize2 { size: 17, stroke_width: 2 }
                        } else {
                            Maximize2 { size: 17, stroke_width: 2 }
                        }
                    }
                }
            }
            div {
                id: "editor-timeline-scroll",
                class: "timeline-scroll",
                inert:timeline_minimized().then_some(""),
                aria_hidden:timeline_minimized(),
                onscroll: move |_| sync_editor_timeline_scroll_metrics(
                    timeline_scroll_left,
                    timeline_viewport_width,
                    timeline_scroll_width,
                ),
                div {
                    class: "timeline-grid",
                    style: "width: {timeline_width_percent:.0}%;",
                    div { class: "timeline-ruler-label" }
                    div {
                        id: "editor-timeline-ruler",
                        class: if scrubbing() { "timeline-ruler scrubbing" } else { "timeline-ruler" },
                        style: "--timeline-ruler-step: {ruler_step_percent:.8}%;",
                        onpointerdown: move |event| {
                            event.prevent_default();
                            let Some(fraction) = editor_timeline_pointer_fraction(
                                event.data().element_coordinates().x,
                            ) else {
                                return;
                            };
                            let raw_seconds = duration_seconds * fraction;
                            let snapped_seconds = snap_timeline_seconds(
                                raw_seconds,
                                duration_seconds,
                                frame_rate_numerator,
                                frame_rate_denominator,
                            );
                            let fraction = snapped_seconds / duration_seconds.max(f64::EPSILON);
                            if let Some(media) = editor_preview_media() {
                                if let Some(ruler) = editor_timeline_ruler() {
                                    let _ = ruler.set_pointer_capture(event.data().pointer_id());
                                }
                                let should_resume = !media.paused();
                                resume_after_scrub.set(should_resume);
                                if should_resume {
                                    let mut playing = playing;
                                    playing.set(false);
                                    let _ = media.pause();
                                }
                                scrubbing.set(true);
                                seek_editor_preview_to_fraction(
                                    fraction, duration_seconds, playhead_seconds, false,
                                );
                            }
                        },
                        onpointermove: move |event| {
                            if scrubbing()
                                && let Some(fraction) = editor_timeline_pointer_fraction(
                                    event.data().element_coordinates().x,
                                )
                            {
                                event.prevent_default();
                                let raw_seconds = duration_seconds * fraction;
                                let snapped_seconds = snap_timeline_seconds(
                                    raw_seconds,
                                    duration_seconds,
                                    frame_rate_numerator,
                                    frame_rate_denominator,
                                );
                                let fraction = snapped_seconds
                                    / duration_seconds.max(f64::EPSILON);
                                seek_editor_preview_to_fraction(
                                    fraction, duration_seconds, playhead_seconds, false,
                                );
                            }
                        },
                        onpointerup: move |event| {
                            if scrubbing()
                                && let Some(fraction) = editor_timeline_pointer_fraction(
                                    event.data().element_coordinates().x,
                                )
                            {
                                let raw_seconds = duration_seconds * fraction;
                                let snapped_seconds = snap_timeline_seconds(
                                    raw_seconds,
                                    duration_seconds,
                                    frame_rate_numerator,
                                    frame_rate_denominator,
                                );
                                let fraction = snapped_seconds / duration_seconds.max(f64::EPSILON);
                                seek_editor_preview_to_fraction(
                                    fraction, duration_seconds, playhead_seconds, false,
                                );
                            }
                            finish_editor_scrub(
                                scrubbing,
                                resume_after_scrub,
                                Some(event.data().pointer_id()),
                            );
                        },
                        onpointercancel: move |event| finish_editor_scrub(
                            scrubbing,
                            resume_after_scrub,
                            Some(event.data().pointer_id()),
                        ),
                        onlostpointercapture: move |_| finish_editor_scrub(
                            scrubbing,
                            resume_after_scrub,
                            None,
                        ),
                        for (tick, left, label, tick_class) in ruler_ticks {
                            span {
                                class: "{tick_class}",
                                key: "tick-{tick}",
                                style: "left: {left:.8}%;",
                                "{label}"
                            }
                        }
                        span {
                            class: "timeline-playhead-marker",
                            aria_hidden: "true"
                        }
                        if magnetic_snapping() && let Some(target)=drag_snapshot.as_ref().and_then(|drag|drag.snap_target) {
                            span {class:"timeline-snap-guide",style:format!("left:{:.8}%;",target as f64*100.0/duration as f64),aria_hidden:"true"}
                        }
                        if let Some((start,edge,_))=trim_readout {
                            span {class:"timeline-trim-guide",style:format!("left:{:.8}%;",(edge as f64*100.0/duration.max(1) as f64).clamp(0.0,100.0)),aria_hidden:"true"}
                            span {class:"timeline-trim-label",style:format!("left:clamp(68px,{:.8}%,calc(100% - 68px));",(edge as f64*100.0/duration.max(1) as f64).clamp(0.0,100.0)),aria_hidden:"true",
                                {format!("{} {}",if start {"Start"}else{"End"},fmt_timeline_time(edge as f64/f64::from(ticks_per_second),true))}
                            }
                        }
                    }
                    div { class: "timeline-ruler-add-spacer" }
                    TimelineTracks {
                        magnetic_snapping,
                        project: project.clone(),
                        asset_paths: asset_paths.clone(),
                        selected_clip: selected_clip.clone(),
                        on_select,
                        busy,
                        session,
                        error,
                        can_undo,
                        can_redo,
                        playing,
                        playhead_seconds,
                        dragging_clip,
                        drag_snapshot: drag_snapshot.clone(),
                        trim_edge:trim_readout.map(|(_,edge,_)|edge),
                        drag_positions: drag_positions.clone(),
                        duration,
                        ticks_per_second,
                        duration_seconds,
                        frame_rate_numerator,
                        frame_rate_denominator,
                    }
                    caption_timeline::CaptionTimeline {
                        magnetic_snapping,
                        trim_edge:trim_readout.map(|(_,edge,_)|edge),
                        project: project.clone(), selected_clip: selected_clip.clone(), on_select,
                        session, busy, error, can_undo, can_redo, playing, playhead_seconds,
                    }
                }
            }
        }
    }
}

// The same five rates as the previous picker; no continuous/custom speed edits.
const TRACK_SPEED_STEPS: [(&str,u16);5]=[("0.25×",250),("0.5×",500),("1×",1000),("2×",2000),("3×",3000)];

#[component]
pub(super) fn TrackSpeedPicker(value:Option<u16>,disabled:bool,on_select:EventHandler<u16>, scope_label:Option<String>)->Element {
    let scope_label=scope_label.unwrap_or_else(||"Video speed".to_owned());
    let initial=TRACK_SPEED_STEPS.iter().position(|(_,speed)|Some(*speed)==value).unwrap_or(2);
    let mut draft=use_signal(||initial as f64);
    let mut touched=use_signal(||false);
    let mut previous=use_signal(||(value,disabled));
    let old=previous();
    if value!=old.0 || (old.1&&!disabled) {
        draft.set(initial as f64);
        touched.set(false);
    }
    if old!=(value,disabled){previous.set((value,disabled));}
    let index=(draft().round() as usize).min(4);
    let label=if value.is_none()&&!touched(){"Mixed"}else{TRACK_SPEED_STEPS[index].0};
    rsx! {
        div {class:"timeline-speed-menu",role:"group",aria_label:scope_label.clone(),onclick:move |event|event.stop_propagation(),
            div {class:"timeline-speed-heading",strong {"{label}"}span {"{scope_label}"}}
            div {class:"timeline-speed-rail",
                SettingsSlider {value:initial as f64,min:0.0,max:4.0,step:1.0,class:"timeline-speed-slider".to_owned(),aria_label:scope_label.clone(),aria_value_text:format!("{label} speed"),disabled,
                    oninput:move |next:f64|{touched.set(true);draft.set(next);},
                    oncommit:move |next:f64|{on_select.call(TRACK_SPEED_STEPS[(next.round() as usize).min(4)].1);}
                }
                div {class:"timeline-speed-dots",aria_hidden:"true",
                    for step in 0..5 {span {class:if step==index{"active"}else{""}}}
                }
            }
        }
    }
}
