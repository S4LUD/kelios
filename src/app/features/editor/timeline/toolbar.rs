use super::*;
use lucide_dioxus::Magnet;

#[derive(Clone, Copy)]
pub(super) struct ToolbarSignals {
    pub(super) timeline_expanded: Signal<bool>,
    pub(super) timeline_minimized: Signal<bool>,
    pub(super) density_preference: Signal<TrackDensityPreference>,
    pub(super) window_maximized: Signal<bool>,
    pub(super) playing: Signal<bool>,
    pub(super) playhead_seconds: Signal<f64>,
    pub(super) session: Signal<Option<EditorSessionInfo>>,
    pub(super) busy: Signal<bool>,
    pub(super) error: Signal<String>,
    pub(super) can_undo: Signal<bool>,
    pub(super) can_redo: Signal<bool>,
    pub(super) selected_clip_signal: Signal<String>,
    pub(super) magnetic_snapping: Signal<bool>,
    pub(super) speed_menu_open: Signal<bool>,
    pub(super) speed_busy: Signal<bool>,
    pub(super) zoom_index: Signal<usize>,
    pub(super) timeline_scroll_left: Signal<f64>,
    pub(super) timeline_viewport_width: Signal<f64>,
    pub(super) timeline_scroll_width: Signal<f64>,
}

pub(super) struct ToolbarModel {
    pub(super) selected_clip: String,
    pub(super) selection_count: usize,
    pub(super) can_split: bool,
    pub(super) split_clip_id: String,
    pub(super) snapped_playhead_ticks: u64,
    pub(super) snapped_playhead_seconds: f64,
    pub(super) video_track_id: Option<String>,
    pub(super) track_speed: Option<u16>,
    pub(super) compact: bool,
    pub(super) trim_readout: Option<(bool, u64, u64)>,
    pub(super) ticks_per_second: u32,
    pub(super) show_milliseconds: bool,
    pub(super) current_seconds: f64,
    pub(super) duration_seconds: f64,
    pub(super) playhead_percent: f64,
    pub(super) zoom: f64,
    pub(super) can_delete_selected: bool,
    pub(super) delete_clip_id: String,
}

pub(super) fn render_timeline_toolbar(
    project: &ProjectManifest,
    signals: ToolbarSignals,
    model: ToolbarModel,
) -> Element {
    let ToolbarSignals {
        mut timeline_expanded,
        mut timeline_minimized,
        mut density_preference,
        window_maximized,
        playing,
        playhead_seconds,
        session,
        busy,
        error,
        can_undo,
        can_redo,
        selected_clip_signal,
        mut magnetic_snapping,
        mut speed_menu_open,
        speed_busy,
        zoom_index,
        timeline_scroll_left,
        timeline_viewport_width,
        timeline_scroll_width,
    } = signals;
    let ToolbarModel {
        selected_clip,
        selection_count,
        can_split,
        split_clip_id,
        snapped_playhead_ticks,
        snapped_playhead_seconds,
        video_track_id,
        track_speed,
        compact,
        trim_readout,
        ticks_per_second,
        show_milliseconds,
        current_seconds,
        duration_seconds,
        playhead_percent,
        zoom,
        can_delete_selected,
        delete_clip_id,
    } = model;
    rsx! {
    div {
        class: "panel-heading timeline-heading",
        onclick: move |event| event.stop_propagation(),
        div { class: "timeline-toolbar-group timeline-toolbar-start",
            if selection_count>1 {
                span {class:"timeline-selection-count",role:"status",title:"Drag across tracks or Ctrl-click to select clips. Drag a selected clip to move the group, or drag an edge to resize. Escape clears it.","{selection_count} selected"}
            }
            timeline_selection::LinkControls {}
            button {r#type:"button",class:"timeline-tool-button timeline-pause-add",aria_label:"Add timeline pause",title:"Add timeline pause",disabled:busy()||!project.has_timeline_content(),
                onclick:move |_|{if let Some(mut actions)=try_consume_context::<super::pauses::PauseActions>(){actions.edit.set(Some(String::new()));}},Pause {size:15} Plus {size:9}}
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
                    button {class:"timeline-menu-dismiss",r#type:"button",tabindex:"-1",aria_label:"Close track speed",
                        onclick:move |event|{event.stop_propagation();speed_menu_open.set(false);}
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
                    fmt_timeline_time(pause_readout_times(current_seconds,duration_seconds).0, show_milliseconds),
                    fmt_timeline_time(project.output_duration_seconds(), show_milliseconds)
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
                    "Delete selected clips"
                },
                aria_label: if selection_count>1 {"Delete selected clips"}else{"Delete selected clip"},
                disabled: busy() || !can_delete_selected,
                onclick: move |_| {
                    if selection_count>1 {timeline_selection::delete_selected();return;}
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
    }
}
