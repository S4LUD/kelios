use super::editor_timeline_support::*;
use super::*;
use lucide_dioxus::{Copy,ChevronRight,Gauge,Trash};

#[derive(Clone, PartialEq)]
struct ClipSpeedMenu {
    audio: bool,
    show_speed: bool,
    can_speed: bool,
    clip_id: String,
    owner_path: String,
    owner_session: Option<String>,
    x: f64,
    y: f64,
}

fn clip_speed_menu_position(x: f64, y: f64, width: f64, height: f64) -> (f64, f64) {
    let left = x.clamp(12.0, (width - 272.0).max(12.0));
    let top = if y >= 124.0 { y - 112.0 } else { y + 6.0 };
    (left, top.clamp(12.0, (height - 124.0).max(12.0)))
}

#[component]
pub(super) fn TimelineTracks(
    magnetic_snapping: Signal<bool>,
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
    trim_edge:Option<u64>,
    drag_positions: std::collections::HashMap<String, u64>,
    duration: u64,
    ticks_per_second: u32,
    duration_seconds: f64,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
) -> Element {
    let mute_busy = use_signal(|| false);
    let transition_actions=try_consume_context::<editor_transitions::TransitionActions>();
    let mut clip_speed_menu = use_signal(|| None::<ClipSpeedMenu>);
    use_effect(move || {
        let Some(menu)=clip_speed_menu() else {return;};
        spawn(async move {
            next_animation_frame().await;
            if clip_speed_menu.peek().as_ref()!=Some(&menu) {return;}
            let selector=if menu.show_speed {"#editor-video-clip-menu input"}else{"#editor-video-clip-menu [role='menuitem']"};
            if let Some(node)=web_sys::window().and_then(|w|w.document()).and_then(|d|d.query_selector(selector).ok().flatten()).and_then(|e|e.dyn_into::<web_sys::HtmlElement>().ok()) {let _=node.focus();}
        });
    });
    let drag_project = std::rc::Rc::new(project.clone());
    rsx! {
        for track in project.tracks.iter().filter(|track| !matches!(
            track.kind,
            TrackKind::Camera | TrackKind::Annotations
        ) && !(matches!(track.kind,TrackKind::Stickers|TrackKind::Audio) && track.clips.is_empty())) {
            div { class: if matches!(track.kind,TrackKind::Microphone|TrackKind::SystemAudio) {"timeline-track-row timeline-recorded-audio-row"}else{"timeline-track-row"}, key: "{track.id}",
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
                } else {
                    div {
                        class: "timeline-track-label",
                        title: "{track.name}",
                        aria_label: "{track.name}",
                        {timeline_track_icon(track.kind, false)}
                    }
                }
                div {
                    class: if drag_snapshot.as_ref().is_some_and(|drag| {
                        drag.original_track_id.is_some() && drag.target_track_id.as_deref() == Some(track.id.as_str())
                            && matches!(drag.kind, TimelineClipDragKind::Move)
                    }) {
                        if drag_snapshot.as_ref().is_some_and(|drag| drag.drop_valid) { "timeline-lane element-drop-valid" } else { "timeline-lane element-drop-invalid" }
                    } else { "timeline-lane" },
                    "data-layer-track": matches!(track.kind,TrackKind::Stickers|TrackKind::Audio).then(|| track.id.clone()),
                    "data-layer-kind": if track.kind==TrackKind::Audio {Some("audio")}else if track.kind==TrackKind::Stickers {Some("element")}else{None},
                    onclick: move |_| on_select.call(String::new()),
                    span {
                        class: "timeline-playhead-segment",
                        aria_hidden: "true"
                    }
                    if let Some(edge)=trim_edge {
                        span {class:"timeline-trim-guide",style:format!("left:{:.8}%;",(edge as f64*100.0/duration.max(1) as f64).clamp(0.0,100.0)),aria_hidden:"true"}
                    }
                    if let Some(target)=timeline_selection::snap_target() {
                        span {class:"timeline-snap-guide",style:format!("left:{:.8}%;",target as f64*100.0/duration as f64),aria_hidden:"true"}
                    }
                    if magnetic_snapping() && let Some(target)=drag_snapshot.as_ref().and_then(|drag|drag.snap_target) {
                        span {class:"timeline-snap-guide",style:format!("left:{:.8}%;",target as f64*100.0/duration as f64),aria_hidden:"true"}
                    }
                    if let Some(drag) = drag_snapshot.as_ref().filter(|drag| {
                        drag.original_track_id.is_some() && drag.target_track_id.as_deref() == Some(track.id.as_str())
                            && drag.original_track_id != drag.target_track_id
                            && matches!(drag.kind, TimelineClipDragKind::Move)
                    }) {
                        span {
                            class: "timeline-element-drop-preview",
                            style: format!("left: {:.5}%; width: {:.5}%;", drag.proposed_start_ticks as f64 * 100.0 / duration as f64, drag.proposed_duration_ticks as f64 * 100.0 / duration as f64),
                            aria_hidden: "true",
                            if drag.drop_valid { "Move here" } else { "Not enough space" }
                        }
                    }
                    for clip in track.clips.iter() {
                        {
                            let asset = project.assets.iter()
                                .find(|asset| asset.id == clip.asset_id);
                            let ripple_drag = track.kind == TrackKind::Screen;
                            let resizable_element = track.kind == TrackKind::Stickers;
                            let layer_audio = track.kind == TrackKind::Audio;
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
                            let (displayed_start,displayed_duration)=timeline_selection::preview(&clip.id).unwrap_or((displayed_start,displayed_duration));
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
                            let filmstrip_source = asset.filter(|asset| matches!(asset.kind,AssetKind::Video|AssetKind::Image))
                                .and_then(|_|asset_paths.iter().find(|path|path.asset_id==clip.asset_id)).map(|path|convert_file_src(&path.path));
                            let has_thumbnail = has_thumbnail || filmstrip_source.is_some();
                            let clip_id = clip.id.clone();
                            let click_clip_id = clip.id.clone();
                            let context_clip_id = clip.id.clone();
                            let edit_clip_id = clip.id.clone();
                            let can_change_clip_speed = track.kind == TrackKind::Screen
                                && asset.is_some_and(|asset| asset.kind == AssetKind::Video);
                            let main_visual=track.kind==TrackKind::Screen && asset.is_some_and(|asset|matches!(asset.kind,AssetKind::Video|AssetKind::Image));
                            let is_imported_audio = matches!(track.kind, TrackKind::Audio | TrackKind::SoundEffects | TrackKind::GeneratedVoice)
                                && asset.is_some_and(|asset|asset.kind == AssetKind::Audio);
                            let drag_clip_id = clip.id.clone();
                            let source_element_track = (resizable_element || layer_audio).then(|| track.id.clone());
                            let pointer_project = drag_project.clone();
                            let clip_start_ticks = clip.timeline_start_ticks;
                            let clip_duration_ticks = clip.duration_ticks;
                            let audio_max_end=clip.timeline_start_ticks.saturating_add(asset.map_or(clip.duration_ticks,|asset|asset.duration_ticks.saturating_sub(clip.source_start_ticks)))
                                .min(track.clips.iter().filter(|other|other.id!=clip.id && other.timeline_start_ticks>=clip.timeline_start_ticks.saturating_add(clip.duration_ticks)).map(|other|other.timeline_start_ticks).min().unwrap_or(u64::MAX));
                            let audio_min_start=clip.timeline_start_ticks.saturating_sub(clip.source_start_ticks)
                                .max(track.clips.iter().filter(|other|other.id!=clip.id && other.timeline_start_ticks.saturating_add(other.duration_ticks)<=clip.timeline_start_ticks).map(|other|other.timeline_start_ticks.saturating_add(other.duration_ticks)).max().unwrap_or(0));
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
                                        if let Some(mut actions)=try_consume_context::<element_editor::ElementActionContext>() {
                                            actions.menu.set(None);
                                            actions.settings_open.set(true);
                                        }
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
                                    onpointermove: move |event| {
                                        if timeline_selection::move_pointer(&event) {return;}
                                        let Some(mut drag) = dragging_clip.read().as_ref()
                                            .filter(|drag| drag.clip_id == clip_id && !drag.committing && drag.pointer_id == event.data().pointer_id())
                                            .cloned()
                                        else {
                                            return;
                                        };
                                        if !event.data().held_buttons().contains(dioxus::html::input_data::MouseButton::Primary) {
                                            finish_timeline_clip_drag(dragging_clip, event.data().pointer_id(), true, session, busy, error, can_undo, can_redo);
                                            return;
                                        }
                                        let point = event.data().client_coordinates();
                                        if !drag.activate_at(point.x, point.y) { return; }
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
                                                if drag.audio && matches!(drag.kind,TimelineClipDragKind::TrimEnd) {audio_max_end as f64/f64::from(ticks_per_second.max(1))}else{duration_seconds},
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
                                                let maximum = if drag.audio {duration}else{duration.saturating_sub(drag.original_duration_ticks)};
                                                let raw = (drag.original_start_ticks as f64
                                                    + delta_ticks)
                                                    .clamp(0.0, maximum as f64);
                                                // Small sideways pointer jitter during a vertical
                                                // lane move must not re-snap the original timing.
                                                drag.proposed_start_ticks = if drag.original_track_id.is_some()
                                                    && (event.data().client_coordinates().x - drag.pointer_start_x).abs() <= 6.0 {
                                                    drag.original_start_ticks
                                                } else { snap_ticks(raw).min(maximum) };
                                                drag.proposed_duration_ticks =
                                                    drag.original_duration_ticks;
                                                if drag.original_track_id.is_some() {
                                                    let point = event.data().client_coordinates();
                                                    drag.target_track_id = element_track_at_pointer(point.x, point.y, drag.audio);
                                                    drag.drop_valid = drag.target_track_id.as_ref().is_some_and(|track_id| {
                                                        if drag.audio {pointer_project.validate_audio_track_move(&drag.clip_id, track_id, drag.proposed_start_ticks).is_ok()}
                                                        else {pointer_project.validate_element_track_move(&drag.clip_id, track_id, drag.proposed_start_ticks).is_ok()}
                                                    });
                                                }
                                            }
                                            TimelineClipDragKind::TrimStart => {
                                                let original_end = drag.original_start_ticks
                                                    .saturating_add(drag.original_duration_ticks);
                                                let maximum = original_end.saturating_sub(minimum_ticks);
                                                let minimum=if drag.audio {audio_min_start}else{0};
                                                let raw = (drag.original_start_ticks as f64
                                                    + delta_ticks)
                                                    .clamp(minimum.min(maximum) as f64, maximum as f64);
                                                drag.proposed_start_ticks = snap_ticks(raw).min(maximum);
                                                drag.proposed_duration_ticks = original_end
                                                    .saturating_sub(drag.proposed_start_ticks)
                                                    .max(minimum_ticks);
                                            }
                                            TimelineClipDragKind::TrimEnd => {
                                                let maximum_end=if drag.audio {audio_max_end}else{duration};
                                                let minimum_end = drag.original_start_ticks
                                                    .saturating_add(minimum_ticks)
                                                    .min(maximum_end);
                                                let original_end = drag.original_start_ticks
                                                    .saturating_add(drag.original_duration_ticks);
                                                let raw = (original_end as f64 + delta_ticks)
                                                    .clamp(minimum_end as f64, maximum_end as f64);
                                                let proposed_end = snap_ticks(raw)
                                                    .clamp(minimum_end, maximum_end);
                                                drag.proposed_start_ticks = drag.original_start_ticks;
                                                drag.proposed_duration_ticks = proposed_end
                                                    .saturating_sub(drag.original_start_ticks)
                                                    .max(minimum_ticks);
                                            }
                                        }
                                        drag.snap_target=None;
                                        let vertical_lane_move=matches!(drag.kind,TimelineClipDragKind::Move)
                                            && drag.original_track_id.is_some() && (point.x-drag.pointer_start_x).abs()<=6.0;
                                        if magnetic_snapping() && !event.modifiers().alt() && !vertical_lane_move
                                            && !(drag.ripple && matches!(drag.kind,TimelineClipDragKind::Move)) {
                                            let playhead=(editor_playback_timeline_seconds().unwrap_or(playhead_seconds()).max(0.0)*f64::from(ticks_per_second.max(1))).round() as u64;
                                            let video_end=pointer_project.tracks.iter().filter(|track|track.kind==TrackKind::Screen)
                                                .flat_map(|track|&track.clips).map(|clip|clip.timeline_start_ticks.saturating_add(clip.duration_ticks)).max().unwrap_or(duration);
                                            let mut targets=vec![playhead,video_end,duration,0];
                                            for segment in pointer_project.transcripts.iter().flat_map(|t|&t.segments) {
                                                targets.push(segment.start_ticks);targets.push(segment.end_ticks);
                                            }
                                            for clip in pointer_project.tracks.iter().flat_map(|track|&track.clips).filter(|clip|clip.id!=drag.clip_id) {
                                                targets.push(clip.timeline_start_ticks);
                                                targets.push(clip.timeline_start_ticks.saturating_add(clip.duration_ticks));
                                            }
                                            let original_end=drag.original_start_ticks.saturating_add(drag.original_duration_ticks);
                                            let (raw,bounds,offset)=match drag.kind {
                                                TimelineClipDragKind::Move => (drag.original_start_ticks as f64+delta_ticks,0..=if drag.audio {duration}else{duration.saturating_sub(drag.original_duration_ticks)},Some(drag.original_duration_ticks)),
                                                TimelineClipDragKind::TrimStart => {
                                                    let max=original_end.saturating_sub(minimum_ticks);
                                                    ((drag.original_start_ticks as f64)+delta_ticks,if drag.audio {audio_min_start.min(max)}else{0}..=max,None)
                                                },
                                                TimelineClipDragKind::TrimEnd => {
                                                    let max=if drag.audio {audio_max_end}else{duration};
                                                    (original_end as f64+delta_ticks,drag.original_start_ticks.saturating_add(minimum_ticks).min(max)..=max,None)
                                                },
                                            };
                                            if let Some((position,target))=magnetic_snap_position(raw,bounds,offset,&targets,8.0*duration as f64/ruler_width,|position| {
                                                if matches!(drag.kind,TimelineClipDragKind::Move) {
                                                    if drag.original_track_id.is_none() {return true;}
                                                    let Some(track)=drag.target_track_id.as_ref() else {return false;};
                                                    return if drag.audio {pointer_project.validate_audio_track_move(&drag.clip_id,track,position).is_ok()}
                                                        else {pointer_project.validate_element_track_move(&drag.clip_id,track,position).is_ok()};
                                                }
                                                if !drag.audio {return true;}
                                                let (start,end)=if matches!(drag.kind,TimelineClipDragKind::TrimStart) {(position,original_end)}else{(drag.original_start_ticks,position)};
                                                pointer_project.tracks.iter().find(|track|track.clips.iter().any(|clip|clip.id==drag.clip_id)).is_some_and(|track|
                                                    track.clips.iter().all(|clip|clip.id==drag.clip_id || end<=clip.timeline_start_ticks || start>=clip.timeline_start_ticks.saturating_add(clip.duration_ticks)))
                                            }) {
                                                match drag.kind {
                                                    TimelineClipDragKind::Move => drag.proposed_start_ticks=position,
                                                    TimelineClipDragKind::TrimStart => {drag.proposed_start_ticks=position;drag.proposed_duration_ticks=original_end-position;},
                                                    TimelineClipDragKind::TrimEnd => drag.proposed_duration_ticks=position-drag.original_start_ticks,
                                                }
                                                drag.snap_target=Some(target);
                                                // A snap can turn a nearby blocked drop into a valid
                                                // exact-fit placement. Refresh its feedback together.
                                                if matches!(drag.kind,TimelineClipDragKind::Move) && drag.original_track_id.is_some() {
                                                    drag.drop_valid=true;
                                                }
                                            }
                                        }
                                        dragging_clip.set(Some(drag));
                                    },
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
                                    if (resizable_element || layer_audio) && selected {
                                        span {
                                            class: "timeline-clip-resize-handle start",
                                            title: "Adjust element start",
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
                                        span {
                                            class: "timeline-clip-resize-handle end",
                                            title: "Adjust element end",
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
                    if track.kind==TrackKind::Screen {
                        for cut in project.video_transition_cuts(&track.id).unwrap_or_default() {
                            {let applied=track.clips.iter().find(|clip|clip.id==cut.from_clip_id).is_some_and(|clip|clip.transition_out.is_some());
                            rsx! {button {r#type:"button",class:if applied {"timeline-transition-marker active"}else{"timeline-transition-marker"},title:format!("{} transition at {}",if applied {"Edit"}else{"Add"},fmt_timeline_time(cut.at_ticks as f64/f64::from(ticks_per_second),true)),
                                aria_label:"Edit video transition",disabled:busy()||transition_actions.is_none(),
                                style:format!("left:{:.8}%;",cut.at_ticks as f64*100.0/duration.max(1) as f64),
                                onpointerdown:move |event|{event.stop_propagation();},
                                onclick:{let id=cut.from_clip_id.clone();move |event|{event.stop_propagation();if let Some(actions)=transition_actions{actions.open.call(id.clone());}}},
                                if applied {lucide_dioxus::ArrowRightLeft {size:12,stroke_width:2}}else{Plus {size:12,stroke_width:2}}
                            }}}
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
        if let Some(menu) = clip_speed_menu.read().as_ref().filter(|menu| session.read().as_ref().is_some_and(|owner|
            owner.output_path == menu.owner_path && owner.native_session_id() == menu.owner_session)) {
            if let Some(current_speed) = project.tracks.iter().flat_map(|track| &track.clips).find(|clip| clip.id == menu.clip_id).map(|clip| clip.speed_milli) {
                button { class: "clip-speed-menu-dismiss", r#type: "button", aria_label: "Close clip speed menu",
                    onclick: move |event| { event.stop_propagation(); clip_speed_menu.set(None); }
                }
                div {id:"editor-video-clip-menu",class:if menu.audio || menu.show_speed {"clip-speed-menu"}else{"dropdown-menu element-context-menu clip-speed-menu"}, role:if menu.show_speed {"group"}else{"menu"}, aria_label: if menu.audio {"Audio clip actions"}else if menu.show_speed {"Clip speed"}else{"Video clip actions"}, tabindex: "-1", autofocus: true,
                    style: format!("left: {:.1}px; top: {:.1}px;", menu.x, menu.y),
                    onpointerdown: move |event| event.stop_propagation(),
                    onclick: move |event| event.stop_propagation(),
                    onkeydown: move |event| {
                        event.stop_propagation();
                        if event.key()==Key::Escape { event.prevent_default();
                            if let Some(mut menu)=clip_speed_menu().filter(|menu|menu.show_speed) {menu.show_speed=false;clip_speed_menu.set(Some(menu));}else{clip_speed_menu.set(None);}
                        }
                        if event.key()==Key::ArrowRight && web_sys::window().and_then(|w|w.document()).and_then(|d|d.active_element()).is_some_and(|node|node.get_attribute("aria-haspopup").as_deref()==Some("true")) {
                            event.prevent_default();if let Some(mut menu)=clip_speed_menu(){menu.show_speed=true;clip_speed_menu.set(Some(menu));}
                        }
                        if matches!(event.key(),Key::ArrowDown|Key::ArrowUp|Key::Home|Key::End) && !clip_speed_menu().is_some_and(|menu|menu.show_speed) {
                            event.prevent_default();
                            if let Some(doc)=web_sys::window().and_then(|w|w.document()) {
                                if let Ok(items)=doc.query_selector_all("#editor-video-clip-menu [role='menuitem']:not(:disabled)") {
                                    let count=items.length();
                                    if count>0 {
                                        let active=doc.active_element();
                                        let index=(0..count).find(|i|items.item(*i).is_some_and(|node|active.as_ref().is_some_and(|el|node.is_same_node(Some(el))))).unwrap_or(0);
                                        let next=match event.key(){Key::Home=>0,Key::End=>count-1,Key::ArrowUp=>(index+count-1)%count,_=>(index+1)%count};
                                        if let Some(node)=items.item(next).and_then(|node|node.dyn_into::<web_sys::HtmlElement>().ok()) {let _=node.focus();}
                                    }
                                }
                            }
                        }
                    },
                    if menu.audio {
                        button { disabled:busy() || !project.audio_duration_trimmed_to_video(&menu.clip_id).is_ok_and(|duration|project.tracks.iter().flat_map(|track|&track.clips).any(|clip|clip.id==menu.clip_id && duration<clip.duration_ticks)),
                            onclick:{let id=menu.clip_id.clone(); move |_| {
                                clip_speed_menu.set(None);
                                submit_editor_edit(EditOperation::TrimAudioToVideoEnd{clip_id:id.clone()},session,busy,error,can_undo,can_redo);
                            }},
                            "Trim to video end"
                        }
                    } else if menu.show_speed {
                    super::editor_timeline::TrackSpeedPicker {
                            value: Some(current_speed), disabled: busy(), scope_label: "Clip speed".to_owned(),
                            on_select: {
                                let clip_id = menu.clip_id.clone();
                                let owner_path = menu.owner_path.clone();
                                let owner_session = menu.owner_session.clone();
                                move |speed| {
                                    clip_speed_menu.set(None);
                                    if busy() || current_speed == speed { return; }
                                    if !session.peek().as_ref().is_some_and(|owner| owner.output_path == owner_path && owner.native_session_id() == owner_session) { return; }
                                    submit_editor_edit(EditOperation::SetClipSpeed { clip_id: clip_id.clone(), speed_milli: speed }, session, busy, error, can_undo, can_redo);
                                }
                            }
                    }
                    } else {
                        button {class:"dropdown-option",role:"menuitem",disabled:busy()||editor_commands::editor_edits_pending(),
                            onclick:{let id=menu.clip_id.clone();let owner=(menu.owner_path.clone(),menu.owner_session.clone());move |_| {
                                clip_speed_menu.set(None);
                                if !session.peek().as_ref().is_some_and(|s|s.output_path==owner.0 && s.native_session_id()==owner.1) {return;}
                                submit_editor_edit(EditOperation::DuplicateVideo {clip_id:id.clone()},session,busy,error,can_undo,can_redo);
                            }},Copy {size:15}"Duplicate"
                        }
                        if menu.can_speed {
                            button {class:"dropdown-option",role:"menuitem",aria_haspopup:"true",disabled:busy(),
                                onclick:move |_| {if let Some(mut menu)=clip_speed_menu(){menu.show_speed=true;clip_speed_menu.set(Some(menu));}},
                                Gauge {size:15}"Speed" ChevronRight {size:15}
                            }
                        }
                        button {class:"dropdown-option",role:"menuitem",disabled:busy()||editor_commands::editor_edits_pending(),
                            onclick:{let id=menu.clip_id.clone();let owner=(menu.owner_path.clone(),menu.owner_session.clone());move |_| {
                                clip_speed_menu.set(None);
                                if !session.peek().as_ref().is_some_and(|s|s.output_path==owner.0 && s.native_session_id()==owner.1) {return;}
                                submit_editor_edit(EditOperation::DeleteClip {clip_id:id.clone()},session,busy,error,can_undo,can_redo);
                            }},Trash {size:15}"Delete"
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod clip_speed_menu_tests {
    use super::*;
    #[test]
    fn context_menu_stays_in_viewport_and_prefers_above_the_click() {
        assert_eq!(clip_speed_menu_position(1800.0, 900.0, 1920.0, 1080.0), (1648.0, 788.0));
        assert_eq!(clip_speed_menu_position(20.0, 30.0, 500.0, 640.0), (20.0, 36.0));
    }
}
