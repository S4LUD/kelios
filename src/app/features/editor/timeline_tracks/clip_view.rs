use super::*;

pub(super) fn render_timeline_clip(
    project: &ProjectManifest,
    time_map: &TimelineTimeMap,
    track: &kelios_project::ProjectTrack,
    clip: &kelios_project::TimelineClip,
    asset_paths: &[EditorAssetPath],
    selected_clip: &str,
    drag_snapshot: Option<&TimelineClipDrag>,
    drag_positions: &std::collections::HashMap<String, u64>,
    drag_project: &std::rc::Rc<ProjectManifest>,
    signals: ClipInteractionSignals,
    scale: TimelineScale,
) -> Element {
    let ClipInteractionSignals {
        on_select,
        busy,
        session,
        error,
        can_undo,
        can_redo,
        mut dragging_clip,
        mut clip_speed_menu,
        ..
    } = signals;
    let TimelineScale {
        ticks_per_second,
        ..
    } = scale;
    let asset = project
        .assets
        .iter()
        .find(|asset| asset.id == clip.asset_id);
    let ripple_drag = track.kind == TrackKind::Screen;
    let resizable_element = track.kind == TrackKind::Stickers;
    let layer_audio = track.kind == TrackKind::Audio;
    let image_clip=asset.is_some_and(|asset|asset.kind==AssetKind::Image);
    let resizable_image=image_clip && matches!(track.kind,TrackKind::Screen|TrackKind::Media);
    let has_cut_before = ripple_drag
        && track.clips.iter().any(|other| {
            other.id != clip.id
                && other
                    .timeline_start_ticks
                    .saturating_add(other.duration_ticks)
                    .saturating_add(other.transition_out.filter(|effect|effect.inserted).map_or(0,|effect|effect.duration_ticks))
                    == clip.timeline_start_ticks
        });
    let has_cut_after = ripple_drag
        && track.clips.iter().any(|other| {
            other.id != clip.id
                && clip
                    .timeline_start_ticks
                    .saturating_add(clip.duration_ticks)
                    .saturating_add(clip.transition_out.filter(|effect|effect.inserted).map_or(0,|effect|effect.duration_ticks))
                    == other.timeline_start_ticks
        });
    let directly_dragged = drag_snapshot
        .as_ref()
        .is_some_and(|drag| drag.clip_id == clip.id);
    let displayed_start = drag_positions
        .get(&clip.id)
        .copied()
        .or_else(|| {
            drag_snapshot
                .as_ref()
                .filter(|drag| drag.clip_id == clip.id)
                .map(|drag| drag.proposed_start_ticks)
        })
        .unwrap_or(clip.timeline_start_ticks);
    let displayed_duration = drag_snapshot
        .as_ref()
        .filter(|drag| drag.clip_id == clip.id)
        .map(|drag| drag.proposed_duration_ticks)
        .unwrap_or(clip.duration_ticks);
    let (displayed_start, displayed_duration) =
        timeline_selection::preview(&clip.id).unwrap_or((displayed_start, displayed_duration));
    let (visual_start,visual_duration)=transition_interval::clip_visual_bounds(time_map,clip,displayed_start,displayed_duration);
    let visual_total = time_map.display_duration() as f64;
    let left = visual_start as f64 * 100.0 / visual_total;
    let width = visual_duration as f64 * 100.0 / visual_total;
    let asset_name = asset
        .and_then(|asset| {
            asset
                .display_name
                .as_deref()
                .or(Some(asset.relative_path.as_str()))
        })
        .unwrap_or("Missing asset");
    let clip_label = if track.kind == TrackKind::Annotations {
        "Annotations"
    } else {
        asset_name
    };
    let waveform_path = asset
        .and_then(|asset| asset.waveform.as_ref())
        .map(|waveform| waveform::mapped_waveform_path(waveform,clip,time_map,displayed_start,displayed_duration,ticks_per_second))
        .unwrap_or_default();
    let thumbnail_source = asset_paths
        .iter()
        .find(|location| location.asset_id == clip.asset_id)
        .and_then(|location| location.thumbnail_path.as_deref())
        .map(convert_file_src);
    let has_thumbnail = thumbnail_source.is_some();
    let filmstrip_source = asset
        .filter(|asset| matches!(asset.kind, AssetKind::Video | AssetKind::Image))
        .and_then(|_| {
            asset_paths
                .iter()
                .find(|path| path.asset_id == clip.asset_id)
        })
        .map(|path| convert_file_src(&path.path));
    let has_thumbnail = has_thumbnail || filmstrip_source.is_some();
    let clip_id = clip.id.clone();
    let click_clip_id = clip.id.clone();
    let context_clip_id = clip.id.clone();
    let edit_clip_id = clip.id.clone();
    let can_change_clip_speed = track.kind == TrackKind::Screen
        && asset.is_some_and(|asset| asset.kind == AssetKind::Video);
    let main_visual = track.kind == TrackKind::Screen
        && asset.is_some_and(|asset| matches!(asset.kind, AssetKind::Video | AssetKind::Image));
    let is_imported_audio = matches!(
        track.kind,
        TrackKind::Audio | TrackKind::SoundEffects | TrackKind::GeneratedVoice
    ) && asset.is_some_and(|asset| asset.kind == AssetKind::Audio);
    let drag_clip_id = clip.id.clone();
    let source_element_track = (resizable_element || layer_audio).then(|| track.id.clone());
    let pointer_project = drag_project.clone();
    let clip_start_ticks = clip.timeline_start_ticks;
    let clip_duration_ticks = clip.duration_ticks;
    let audio_max_end = if resizable_image {
        if ripple_drag {i64::MAX as u64/4}else{
            track.clips.iter().filter(|other|other.id!=clip.id && other.timeline_start_ticks>=clip.timeline_start_ticks.saturating_add(clip.duration_ticks))
                .map(|other|other.timeline_start_ticks).min().unwrap_or(i64::MAX as u64/4)
        }
    }else{clip
        .timeline_start_ticks
        .saturating_add(asset.map_or(clip.duration_ticks, |asset| {
            asset.duration_ticks.saturating_sub(clip.source_start_ticks)
        }))
        .min(
            track
                .clips
                .iter()
                .filter(|other| {
                    other.id != clip.id
                        && other.timeline_start_ticks
                            >= clip
                                .timeline_start_ticks
                                .saturating_add(clip.duration_ticks)
                })
                .map(|other| other.timeline_start_ticks)
                .min()
                .unwrap_or(u64::MAX),
        )};
    let audio_min_start = clip
        .timeline_start_ticks
        .saturating_sub(if resizable_image {clip.timeline_start_ticks}else{clip.source_start_ticks})
        .max(
            track
                .clips
                .iter()
                .filter(|other| {
                    other.id != clip.id
                        && other
                            .timeline_start_ticks
                            .saturating_add(other.duration_ticks)
                            <= clip.timeline_start_ticks
                })
                .map(|other| {
                    other
                        .timeline_start_ticks
                        .saturating_add(other.duration_ticks)
                })
                .max()
                .unwrap_or(0),
        );
    let element_id = timeline_clip_element_id(&clip.id);
    let pointer_element_id = element_id.clone();
    let trim_start_element_id = element_id.clone();
    let trim_end_element_id = element_id.clone();
    let trim_start_clip_id = clip.id.clone();
    let trim_end_clip_id = clip.id.clone();
    let selected = selected_clip == clip.id || timeline_selection::selected(&clip.id);
    let dragging = directly_dragged;
    let select_on_drag = on_select;
    let select_on_click = on_select;
    rsx! {
        if matches!(track.kind,TrackKind::Microphone|TrackKind::SystemAudio) {
            div {
                class:if track.muted || clip.audio.muted {"timeline-clip timeline-recorded-audio-clip muted"}else{"timeline-clip timeline-recorded-audio-clip"},
                key:"{clip.id}",
                style:format!("left:{left:.5}%;width:{width:.5}%;"),
                title:format!("{} · Follows video timing",track.name),
                role:"img",aria_label:format!("{} waveform",track.name),
                if !waveform_path.is_empty() {
                    svg {class:"timeline-waveform",view_box:"0 0 1000 100",preserve_aspect_ratio:"none","aria-hidden":"true",
                        path {d:"{waveform_path}"}
                    }
                }
            }
        } else {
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
            min_width: if visual_duration==0 {"2px"}else{"0"},
            title: format!("{} · {asset_name}", track.name),
            aria_pressed: selected,
            draggable: false,
            oncontextmenu: move |event| {
                event.prevent_default();
                event.stop_propagation();
                if busy() { return; }
                if resizable_element || layer_audio {
                    on_select.call(context_clip_id.clone());
                    let point = event.data().client_coordinates();
                    element_editor::request_element_menu(context_clip_id.clone(), point.x, point.y);
                    return;
                }
                if !main_visual && !is_imported_audio {return;}
                let Some(owner) = session.peek().as_ref().map(|owner| (owner.output_path.clone(), owner.native_session_id())) else { return; };
                let point = event.data().client_coordinates();
                let window = web_sys::window();
                let width = window.as_ref().and_then(|window| window.inner_width().ok()).and_then(|value| value.as_f64()).unwrap_or(800.0);
                let height = window.as_ref().and_then(|window| window.inner_height().ok()).and_then(|value| value.as_f64()).unwrap_or(600.0);
                let (x, y) = clip_speed_menu_position(point.x, point.y, width, height);
                on_select.call(context_clip_id.clone());
                clip_speed_menu.set(Some(ClipSpeedMenu { audio:is_imported_audio, show_speed:false,can_speed:can_change_clip_speed,clip_id: context_clip_id.clone(), owner_path: owner.0, owner_session: owner.1, x, y }));
            },
            onclick: move |event| {
                event.stop_propagation();
                if event.modifiers().ctrl() && (resizable_element || layer_audio) {timeline_selection::consume_click();return;}
                if timeline_selection::consume_click() {return;}
                select_on_click.call(click_clip_id.clone());
            },
            ondoubleclick:move |event| {
                if !(resizable_element || layer_audio) || busy() {return;}
                event.stop_propagation();
                on_select.call(edit_clip_id.clone());
                element_editor::request_element_settings(edit_clip_id.clone());
            },
            onpointerdown: move |event| {
                if timeline_selection::arm(&drag_clip_id,&pointer_element_id,&event,kelios_project::SelectionTransform::Move) {return;}
                if event.data().trigger_button() != Some(dioxus::html::input_data::MouseButton::Primary) { return; }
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
                    snap_target:None,
                    audio:layer_audio,
                    original_track_id: source_element_track.clone(),
                    target_track_id: source_element_track.clone(),
                    drop_valid: true,
                    clip_id: drag_clip_id.clone(),
                    element_id: pointer_element_id.clone(),
                    pointer_id: event.data().pointer_id(),
                    pointer_start_x: event.data().client_coordinates().x,
                    pointer_start_y: event.data().client_coordinates().y,
                    active: false,
                    kind: TimelineClipDragKind::Move,
                    original_start_ticks: clip_start_ticks,
                    proposed_start_ticks: clip_start_ticks,
                    original_duration_ticks: clip_duration_ticks,
                    proposed_duration_ticks: clip_duration_ticks,
                    ripple: ripple_drag,
                    committing: false,
                }));
            },
            onpointermove: move |event| move_clip_pointer(event, &clip_id, &pointer_project, audio_min_start, audio_max_end, signals, scale),
            onpointerup: move |event| {if timeline_selection::finish(&event,true) {return;} finish_timeline_clip_drag(
                dragging_clip, event.data().pointer_id(), true, session, busy, error,
                can_undo, can_redo,
            )},
            onpointercancel: move |event| {if timeline_selection::finish(&event,false) {return;} finish_timeline_clip_drag(
                dragging_clip, event.data().pointer_id(), false, session, busy, error,
                can_undo, can_redo,
            )},
            onlostpointercapture: move |event| {if timeline_selection::finish(&event,false) {return;} finish_timeline_clip_drag(
                dragging_clip, event.data().pointer_id(), false, session, busy, error,
                can_undo, can_redo,
            )},
            if resizable_element {
                span { class: "timeline-element-label",
                    Image { size: 13, stroke_width: 2 }
                    span { "{clip_label}" }
                }
            } else if let Some(source) = filmstrip_source {
                timeline_thumbnails::TimelineFilmstrip {
                    id:element_id.clone(),source,fallback:thumbnail_source.clone(),
                    image:asset.is_some_and(|asset|asset.kind==AssetKind::Image),
                    start:clip.source_start_ticks,span:clip.source_duration_ticks(),ticks_per_second,
                    clip_filter:if main_visual {project.clip_video_adjustments.get(&clip.id).copied().unwrap_or_default()} else {Default::default()},
                    track_filter:if main_visual {project.video_adjustments} else {Default::default()},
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
            if (resizable_element || layer_audio || resizable_image) && selected {
                if !(resizable_image && ripple_drag) {
                span {
                    class: "timeline-clip-resize-handle start",
                    title: "Adjust clip start",
                    aria_hidden: "true",
                    onpointerdown: move |event| {
                        if timeline_selection::arm(&trim_start_clip_id,&trim_start_element_id,&event,kelios_project::SelectionTransform::TrimStart) {return;}
                        if event.data().trigger_button() != Some(dioxus::html::input_data::MouseButton::Primary) { return; }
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
                            snap_target:None,
                            audio:layer_audio,
                            original_track_id: None,
                            target_track_id: None,
                            drop_valid: true,
                            clip_id: trim_start_clip_id.clone(),
                            element_id: trim_start_element_id.clone(),
                            pointer_id: event.data().pointer_id(),
                            pointer_start_x: event.data().client_coordinates().x,
                            pointer_start_y: event.data().client_coordinates().y,
                            active: false,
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
                }
                span {
                    class: "timeline-clip-resize-handle end",
                    title: "Adjust clip duration",
                    aria_hidden: "true",
                    onpointerdown: move |event| {
                        if timeline_selection::arm(&trim_end_clip_id,&trim_end_element_id,&event,kelios_project::SelectionTransform::TrimEnd) {return;}
                        if event.data().trigger_button() != Some(dioxus::html::input_data::MouseButton::Primary) { return; }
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
                            snap_target:None,
                            audio:layer_audio,
                            original_track_id: None,
                            target_track_id: None,
                            drop_valid: true,
                            clip_id: trim_end_clip_id.clone(),
                            element_id: trim_end_element_id.clone(),
                            pointer_id: event.data().pointer_id(),
                            pointer_start_x: event.data().client_coordinates().x,
                            pointer_start_y: event.data().client_coordinates().y,
                            active: false,
                            kind: TimelineClipDragKind::TrimEnd,
                            original_start_ticks: clip_start_ticks,
                            proposed_start_ticks: clip_start_ticks,
                            original_duration_ticks: clip_duration_ticks,
                            proposed_duration_ticks: clip_duration_ticks,
                            ripple: resizable_image && ripple_drag,
                            committing: false,
                        }));
                    }
                }
            }
        }
        }
    }
}
