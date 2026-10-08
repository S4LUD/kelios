use super::editor_timeline_support::*;
use super::*;

#[component]
pub(super) fn TimelineTracks(
    project: ProjectManifest,
    asset_paths: Vec<EditorAssetPath>,
    selected_clip: String,
    on_select: EventHandler<String>,
    busy: Signal<bool>,
    session: Signal<Option<EditorSessionInfo>>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    playing: Signal<bool>,
    playhead_seconds: Signal<f64>,
    dragging_clip: Signal<Option<TimelineClipDrag>>,
    drag_snapshot: Option<TimelineClipDrag>,
    drag_positions: std::collections::HashMap<String, u64>,
    duration: u64,
    ticks_per_second: u32,
    duration_seconds: f64,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
) -> Element {
    let mute_busy = use_signal(|| false);
    let microphone_track = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Microphone);
    let system_audio_track = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::SystemAudio);
    rsx! {
        for track in project.tracks.iter().filter(|track| !matches!(
            track.kind,
            TrackKind::Camera | TrackKind::Annotations | TrackKind::Microphone | TrackKind::SystemAudio
        )) {
            div { class: "timeline-track-row", key: "{track.id}",
                if matches!(
                    track.kind,
                    TrackKind::Audio
                        | TrackKind::Microphone
                        | TrackKind::SystemAudio
                        | TrackKind::SoundEffects
                        | TrackKind::GeneratedVoice
                ) {
                    button {
                        class: if track.muted {
                            "timeline-track-label timeline-track-mute muted"
                        } else {
                            "timeline-track-label timeline-track-mute"
                        },
                        title: if track.muted {
                            format!("Unmute {}", track.name)
                        } else {
                            format!("Mute {}", track.name)
                        },
                        aria_label: if track.muted {
                            format!("Unmute {}", track.name)
                        } else {
                            format!("Mute {}", track.name)
                        },
                        aria_pressed: track.muted,
                        disabled: busy() || mute_busy(),
                        onclick: {
                            let track_id = track.id.clone();
                            let muted = track.muted;
                            move |_| {
                                if !busy() {
                                    submit_editor_track_mute(
                                        track_id.clone(), !muted, EditorTrackMuteSignals {
                                            session, busy: mute_busy, error, can_undo, can_redo,
                                            playing, playhead_seconds,
                                        },
                                    );
                                }
                            }
                        },
                        {timeline_track_icon(track.kind, track.muted)}
                    }
                } else if track.kind == TrackKind::Screen {
                    div {
                        class: "timeline-track-label timeline-recorded-audio-controls",
                        for (audio_track, is_microphone) in [(microphone_track, true), (system_audio_track, false)] {
                            {
                                let track_id = audio_track.map(|audio_track| audio_track.id.clone()).unwrap_or_default();
                                let muted = audio_track.map_or(true, |audio_track| audio_track.muted);
                                let source_name = if is_microphone { "Microphone" } else { "System audio" };
                                rsx! { button {
                                    class: if audio_track.is_none() {
                                        "timeline-recorded-audio-toggle unavailable"
                                    } else if muted {
                                        "timeline-recorded-audio-toggle muted"
                                    } else {
                                        "timeline-recorded-audio-toggle"
                                    },
                                    title: if audio_track.is_none() {
                                        format!("No separate {source_name} in this recording")
                                    } else if muted {
                                        format!("Turn on {source_name}")
                                    } else {
                                        format!("Turn off {source_name}")
                                    },
                                    aria_label: if audio_track.is_none() {
                                        format!("No separate {source_name} in this recording")
                                    } else if muted {
                                        format!("Turn on {source_name}")
                                    } else {
                                        format!("Turn off {source_name}")
                                    },
                                    aria_pressed: !muted,
                                    disabled: busy() || mute_busy() || audio_track.is_none(),
                                    onclick: move |_| {
                                        if !busy() && !track_id.is_empty() {
                                            submit_editor_track_mute(
                                                track_id.clone(), !muted, EditorTrackMuteSignals {
                                                    session, busy: mute_busy, error, can_undo, can_redo,
                                                    playing, playhead_seconds,
                                                },
                                            );
                                        }
                                    },
                                    if is_microphone {
                                        if muted { MicOff { size: 14, stroke_width: 2 } }
                                        else { Mic { size: 14, stroke_width: 2 } }
                                    } else if muted {
                                        VolumeX { size: 14, stroke_width: 2 }
                                    } else {
                                        Volume2 { size: 14, stroke_width: 2 }
                                    }
                                } }
                            }
                        }
                    }
                } else {
                    div {
                        class: "timeline-track-label",
                        title: "{track.name}",
                        aria_label: "{track.name}",
                        {timeline_track_icon(track.kind, false)}
                    }
                }
                div { class: "timeline-lane",
                    onclick: move |_| on_select.call(String::new()),
                    span {
                        class: "timeline-playhead-segment",
                        aria_hidden: "true"
                    }
                    for clip in track.clips.iter() {
                        {
                            let asset = project.assets.iter()
                                .find(|asset| asset.id == clip.asset_id);
                            let ripple_drag = track.kind == TrackKind::Screen;
                            let resizable_element = track.kind == TrackKind::Stickers;
                            let has_cut_before = ripple_drag && track.clips.iter().any(|other| {
                                other.id != clip.id
                                    && other.timeline_start_ticks.saturating_add(other.duration_ticks)
                                        == clip.timeline_start_ticks
                            });
                            let has_cut_after = ripple_drag && track.clips.iter().any(|other| {
                                other.id != clip.id
                                    && clip.timeline_start_ticks.saturating_add(clip.duration_ticks)
                                        == other.timeline_start_ticks
                            });
                            let directly_dragged = drag_snapshot.as_ref()
                                .is_some_and(|drag| drag.clip_id == clip.id);
                            let displayed_start = drag_positions
                                .get(&clip.id)
                                .copied()
                                .or_else(|| {
                                    drag_snapshot.as_ref()
                                        .filter(|drag| drag.clip_id == clip.id)
                                        .map(|drag| drag.proposed_start_ticks)
                                })
                                .unwrap_or(clip.timeline_start_ticks);
                            let displayed_duration = drag_snapshot
                                .as_ref()
                                .filter(|drag| drag.clip_id == clip.id)
                                .map(|drag| drag.proposed_duration_ticks)
                                .unwrap_or(clip.duration_ticks);
                            let left = displayed_start as f64 * 100.0 / duration as f64;
                            let width = displayed_duration as f64 * 100.0 / duration as f64;
                            let asset_name = asset
                                .and_then(|asset| asset.display_name.as_deref().or(Some(asset.relative_path.as_str())))
                                .unwrap_or("Missing asset");
                            let clip_label = if track.kind == TrackKind::Annotations {
                                "Annotations"
                            } else {
                                asset_name
                            };
                            let waveform_path = asset
                                .and_then(|asset| asset.waveform.as_ref())
                                .map(|waveform| waveform_svg_path(waveform, clip, ticks_per_second))
                                .unwrap_or_default();
                            let thumbnail_source = asset_paths
                                .iter()
                                .find(|location| location.asset_id == clip.asset_id)
                                .and_then(|location| location.thumbnail_path.as_deref())
                                .map(convert_file_src);
                            let has_thumbnail = thumbnail_source.is_some();
                            let clip_id = clip.id.clone();
                            let click_clip_id = clip.id.clone();
                            let drag_clip_id = clip.id.clone();
                            let clip_start_ticks = clip.timeline_start_ticks;
                            let clip_duration_ticks = clip.duration_ticks;
                            let element_id = timeline_clip_element_id(&clip.id);
                            let pointer_element_id = element_id.clone();
                            let trim_start_element_id = element_id.clone();
                            let trim_end_element_id = element_id.clone();
                            let trim_start_clip_id = clip.id.clone();
                            let trim_end_clip_id = clip.id.clone();
                            let selected = selected_clip == clip.id;
                            let dragging = directly_dragged;
                            let select_on_drag = on_select;
                            let select_on_click = on_select;
                            rsx! {
                                button {
                                    id: "{element_id}",
                                    class: format!(
                                        "timeline-clip timeline-clip-{}{}{}{}{}{}",
                                        timeline_track_class(track.kind),
                                        if selected { " selected" } else { "" },
                                        if dragging { " dragging" } else { "" },
                                        if track.muted || clip.audio.muted { " muted" } else { "" },
                                        if has_cut_before { " cut-before" } else { "" },
                                        if has_cut_after { " cut-after" } else { "" }
                                    ),
                                    key: "{clip.id}",
                                    style: format!("left: {left:.5}%; width: {width:.5}%;"),
                                    title: format!("{} · {asset_name}", track.name),
                                    aria_pressed: selected,
                                    draggable: false,
                                    onclick: move |event| {
                                        event.stop_propagation();
                                        select_on_click.call(click_clip_id.clone());
                                    },
                                    onpointerdown: move |event| {
                                        if busy() {
                                            return;
                                        }
                                        event.prevent_default();
                                        event.stop_propagation();
                                        select_on_drag.call(drag_clip_id.clone());
                                        if let Some(element) = web_sys::window()
                                            .and_then(|window| window.document())
                                            .and_then(|document| document.get_element_by_id(&pointer_element_id))
                                            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
                                        {
                                            let _ = element.set_pointer_capture(event.data().pointer_id());
                                        }
                                        dragging_clip.set(Some(TimelineClipDrag {
                                            clip_id: drag_clip_id.clone(),
                                            element_id: pointer_element_id.clone(),
                                            pointer_id: event.data().pointer_id(),
                                            pointer_start_x: event.data().client_coordinates().x,
                                            kind: TimelineClipDragKind::Move,
                                            original_start_ticks: clip_start_ticks,
                                            proposed_start_ticks: clip_start_ticks,
                                            original_duration_ticks: clip_duration_ticks,
                                            proposed_duration_ticks: clip_duration_ticks,
                                            ripple: ripple_drag,
                                            committing: false,
                                        }));
                                    },
                                    onpointermove: move |event| {
                                        let Some(mut drag) = dragging_clip.read().as_ref()
                                            .filter(|drag| drag.clip_id == clip_id && !drag.committing)
                                            .cloned()
                                        else {
                                            return;
                                        };
                                        let Some(ruler_width) = editor_timeline_ruler()
                                            .map(|ruler| f64::from(ruler.client_width()))
                                            .filter(|width| *width > 0.0)
                                        else {
                                            return;
                                        };
                                        let delta_ticks = (event.data().client_coordinates().x
                                            - drag.pointer_start_x)
                                            / ruler_width
                                            * duration as f64;
                                        let snap_ticks = |raw_ticks: f64| {
                                            let snapped_seconds = snap_timeline_seconds(
                                                raw_ticks / f64::from(ticks_per_second.max(1)),
                                                duration_seconds,
                                                frame_rate_numerator,
                                                frame_rate_denominator,
                                            );
                                            (snapped_seconds * f64::from(ticks_per_second.max(1)))
                                                .round() as u64
                                        };
                                        let minimum_ticks = ((u64::from(ticks_per_second.max(1))
                                            * u64::from(frame_rate_denominator.max(1)))
                                            / u64::from(frame_rate_numerator.max(1)))
                                            .max(1);
                                        match drag.kind {
                                            TimelineClipDragKind::Move => {
                                                let maximum = duration
                                                    .saturating_sub(drag.original_duration_ticks);
                                                let raw = (drag.original_start_ticks as f64
                                                    + delta_ticks)
                                                    .clamp(0.0, maximum as f64);
                                                drag.proposed_start_ticks = snap_ticks(raw).min(maximum);
                                                drag.proposed_duration_ticks =
                                                    drag.original_duration_ticks;
                                            }
                                            TimelineClipDragKind::TrimStart => {
                                                let original_end = drag.original_start_ticks
                                                    .saturating_add(drag.original_duration_ticks);
                                                let maximum = original_end.saturating_sub(minimum_ticks);
                                                let raw = (drag.original_start_ticks as f64
                                                    + delta_ticks)
                                                    .clamp(0.0, maximum as f64);
                                                drag.proposed_start_ticks = snap_ticks(raw).min(maximum);
                                                drag.proposed_duration_ticks = original_end
                                                    .saturating_sub(drag.proposed_start_ticks)
                                                    .max(minimum_ticks);
                                            }
                                            TimelineClipDragKind::TrimEnd => {
                                                let minimum_end = drag.original_start_ticks
                                                    .saturating_add(minimum_ticks)
                                                    .min(duration);
                                                let original_end = drag.original_start_ticks
                                                    .saturating_add(drag.original_duration_ticks);
                                                let raw = (original_end as f64 + delta_ticks)
                                                    .clamp(minimum_end as f64, duration as f64);
                                                let proposed_end = snap_ticks(raw)
                                                    .clamp(minimum_end, duration);
                                                drag.proposed_start_ticks = drag.original_start_ticks;
                                                drag.proposed_duration_ticks = proposed_end
                                                    .saturating_sub(drag.original_start_ticks)
                                                    .max(minimum_ticks);
                                            }
                                        }
                                        dragging_clip.set(Some(drag));
                                    },
                                    onpointerup: move |_| finish_timeline_clip_drag(
                                        dragging_clip, true, session, busy, error,
                                        can_undo, can_redo,
                                    ),
                                    onpointercancel: move |_| finish_timeline_clip_drag(
                                        dragging_clip, false, session, busy, error,
                                        can_undo, can_redo,
                                    ),
                                    onlostpointercapture: move |_| finish_timeline_clip_drag(
                                        dragging_clip, true, session, busy, error,
                                        can_undo, can_redo,
                                    ),
                                    if resizable_element {
                                        span { class: "timeline-element-label",
                                            Image { size: 13, stroke_width: 2 }
                                            span { "{clip_label}" }
                                        }
                                    } else if let Some(thumbnail_source) = thumbnail_source.as_ref() {
                                            span { class: "timeline-clip-frames",
                                                for frame_index in 0..6 {
                                                    img {
                                                        key: "{clip.id}-frame-{frame_index}",
                                                        src: thumbnail_source.clone(),
                                                        alt: ""
                                                    }
                                                }
                                            }
                                    } else if !waveform_path.is_empty() {
                                        svg {
                                            class: "timeline-waveform",
                                            view_box: "0 0 1000 100",
                                            preserve_aspect_ratio: "none",
                                            path { d: "{waveform_path}" }
                                        }
                                    }
                                    if !resizable_element && !has_thumbnail && waveform_path.is_empty() {
                                        span { class: "timeline-clip-name", "{clip_label}" }
                                    }
                                    if resizable_element && selected {
                                        span {
                                            class: "timeline-clip-resize-handle start",
                                            title: "Adjust element start",
                                            aria_hidden: "true",
                                            onpointerdown: move |event| {
                                                if busy() { return; }
                                                event.prevent_default();
                                                event.stop_propagation();
                                                if let Some(element) = web_sys::window()
                                                    .and_then(|window| window.document())
                                                    .and_then(|document| document.get_element_by_id(&trim_start_element_id))
                                                    .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
                                                {
                                                    let _ = element.set_pointer_capture(event.data().pointer_id());
                                                }
                                                dragging_clip.set(Some(TimelineClipDrag {
                                                    clip_id: trim_start_clip_id.clone(),
                                                    element_id: trim_start_element_id.clone(),
                                                    pointer_id: event.data().pointer_id(),
                                                    pointer_start_x: event.data().client_coordinates().x,
                                                    kind: TimelineClipDragKind::TrimStart,
                                                    original_start_ticks: clip_start_ticks,
                                                    proposed_start_ticks: clip_start_ticks,
                                                    original_duration_ticks: clip_duration_ticks,
                                                    proposed_duration_ticks: clip_duration_ticks,
                                                    ripple: false,
                                                    committing: false,
                                                }));
                                            }
                                        }
                                        span {
                                            class: "timeline-clip-resize-handle end",
                                            title: "Adjust element end",
                                            aria_hidden: "true",
                                            onpointerdown: move |event| {
                                                if busy() { return; }
                                                event.prevent_default();
                                                event.stop_propagation();
                                                if let Some(element) = web_sys::window()
                                                    .and_then(|window| window.document())
                                                    .and_then(|document| document.get_element_by_id(&trim_end_element_id))
                                                    .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
                                                {
                                                    let _ = element.set_pointer_capture(event.data().pointer_id());
                                                }
                                                dragging_clip.set(Some(TimelineClipDrag {
                                                    clip_id: trim_end_clip_id.clone(),
                                                    element_id: trim_end_element_id.clone(),
                                                    pointer_id: event.data().pointer_id(),
                                                    pointer_start_x: event.data().client_coordinates().x,
                                                    kind: TimelineClipDragKind::TrimEnd,
                                                    original_start_ticks: clip_start_ticks,
                                                    proposed_start_ticks: clip_start_ticks,
                                                    original_duration_ticks: clip_duration_ticks,
                                                    proposed_duration_ticks: clip_duration_ticks,
                                                    ripple: false,
                                                    committing: false,
                                                }));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if track.kind == TrackKind::Screen {
                    button {
                        class: "timeline-add-button",
                        title: "Import and append media to the video track",
                        aria_label: "Import and append media to the video track",
                        disabled: busy(),
                        onclick: move |_| submit_editor_asset_import(
                            "video_track", session, busy, error, can_undo, can_redo,
                        ),
                        span { class: "timeline-add-icon",
                            Plus { size: 17, stroke_width: 2 }
                        }
                    }
                } else {
                    div { class: "timeline-add-spacer", aria_hidden: "true" }
                }
            }
        }
    }
}
