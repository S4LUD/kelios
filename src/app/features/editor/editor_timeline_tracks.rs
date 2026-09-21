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
    on_notice: EventHandler<String>,
) -> Element {
    rsx! {
        for track in project.tracks.iter() {
            div { class: "timeline-track-row", key: "{track.id}",
                if matches!(track.kind, TrackKind::Microphone | TrackKind::SystemAudio) {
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
                        disabled: busy(),
                        onclick: {
                            let track_id = track.id.clone();
                            let muted = track.muted;
                            move |_| submit_editor_track_mute(
                                track_id.clone(), !muted, EditorTrackMuteSignals {
                                    session, busy, error, can_undo, can_redo,
                                    playing, playhead_seconds,
                                },
                            )
                        },
                        {timeline_track_icon(track.kind, track.muted)}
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
                    span {
                        class: "timeline-playhead-segment",
                        aria_hidden: "true"
                    }
                    for clip in track.clips.iter() {
                        {
                            let asset = project.assets.iter()
                                .find(|asset| asset.id == clip.asset_id);
                            let ripple_drag = asset.is_some_and(|asset| {
                                matches!(asset.kind, AssetKind::Video | AssetKind::Image)
                            });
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
                            let left = displayed_start as f64 * 100.0 / duration as f64;
                            let width = clip.duration_ticks as f64 * 100.0 / duration as f64;
                            let asset_name = asset
                                .map(|asset| asset.relative_path.as_str())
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
                                    onclick: move |_| select_on_click.call(click_clip_id.clone()),
                                    onpointerdown: move |event| {
                                        if busy() {
                                            return;
                                        }
                                        event.prevent_default();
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
                                            original_start_ticks: clip_start_ticks,
                                            proposed_start_ticks: clip_start_ticks,
                                            duration_ticks: clip_duration_ticks,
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
                                        let raw_ticks = (drag.original_start_ticks as f64
                                            + delta_ticks)
                                            .clamp(
                                                0.0,
                                                duration.saturating_sub(drag.duration_ticks) as f64,
                                            );
                                        let snapped_seconds = snap_timeline_seconds(
                                            raw_ticks / f64::from(ticks_per_second.max(1)),
                                            duration_seconds,
                                            frame_rate_numerator,
                                            frame_rate_denominator,
                                        );
                                        drag.proposed_start_ticks = (snapped_seconds
                                            * f64::from(ticks_per_second.max(1)))
                                            .round()
                                            .clamp(
                                                0.0,
                                                duration.saturating_sub(drag.duration_ticks) as f64,
                                            ) as u64;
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
                                    if let Some(thumbnail_source) = thumbnail_source.as_ref() {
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
                                    if !has_thumbnail && waveform_path.is_empty() {
                                        span { class: "timeline-clip-name", "{clip_label}" }
                                    }
                                }
                            }
                        }
                    }
                }
                button {
                    class: "timeline-add-button",
                    title: format!("Add to {} — Work in progress", track.name),
                    aria_label: format!("Add to {} — Work in progress", track.name),
                    onclick: {
                        let track_name = track.name.clone();
                        let on_notice = on_notice;
                        move |_| on_notice.call(format!(
                            "Adding media to {track_name} is a work in progress and is not available yet."
                        ))
                    },
                    span { class: "timeline-add-icon",
                        Plus { size: 17, stroke_width: 2 }
                    }
                }
            }
        }
    }
}
