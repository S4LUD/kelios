use super::editor_timeline_support::*;
use super::editor_timeline_tracks::TimelineTracks;
use super::*;

#[path = "timeline/layout.rs"]
mod layout;
#[path = "timeline/ruler.rs"]
mod ruler;
#[path = "timeline/scrub.rs"]
mod scrub;
#[path = "timeline/speed_picker.rs"]
mod speed_picker;
#[path = "timeline/toolbar.rs"]
mod toolbar;
#[path = "timeline/pauses.rs"]
mod pauses;

use layout::{TrackDensityPreference, trap_expanded_timeline_focus};
use ruler::{RulerModel, RulerSignals, render_timeline_ruler};
use scrub::use_timeline_scrub;
pub(super) use speed_picker::TrackSpeedPicker;
use toolbar::{ToolbarModel, ToolbarSignals, render_timeline_toolbar};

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

#[component]
pub(super) fn TimelineView(
    mut timeline_expanded: Signal<bool>,
    dragging_clip: Signal<Option<TimelineClipDrag>>,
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
    let scrubbing = use_signal(|| false);
    let pause_edit=use_signal(||None::<String>);
    use_context_provider(||pauses::PauseActions {edit:pause_edit});
    let scrub=use_timeline_scrub(session,playing,playhead_seconds,scrubbing);
    use_context_provider(||timeline_selection::RipplePreview(dragging_clip));
    let mut selection = use_context::<timeline_selection::TimelineSelection>();
    let magnetic_snapping = selection.snapping;
    let mut timeline_minimized = use_signal(|| false);
    let mut window_maximized = use_signal(|| {
        #[cfg(target_arch = "wasm32")]
        {
            web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.document_element())
                .and_then(|root| root.get_attribute("data-window-maximized"))
                .as_deref()
                == Some("true")
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            false
        }
    });
    let density_preference = use_signal(TrackDensityPreference::default);
    let compact = density_preference().compact(window_maximized());
    let mut layout_watcher = use_signal(|| None::<document::Eval>);
    use_future(move || async move {
        let mut watcher =
            document::eval(include_str!("../../../../assets/editor-window-layout.js"));
        layout_watcher.set(Some(watcher));
        while let Ok(maximized) = watcher.recv::<bool>().await {
            if *window_maximized.peek() != maximized {
                window_maximized.set(maximized);
            }
        }
    });
    use_drop(move || {
        if let Some(watcher) = *layout_watcher.peek() {
            let _ = watcher.send(true);
        }
    });
    let mut narration_feedback = use_context::<narration_creator::NarrationFeedback>();
    use_effect(move || {
        let Some((owner, ids)) = (narration_feedback.reveal)() else {
            return;
        };
        let active = session.read();
        let Some(active) = active.as_ref().filter(|active| active.output_path == owner) else {
            narration_feedback.reveal.set(None);
            return;
        };
        let selectable = active.project.selectable_timeline_ids();
        if ids.is_empty() || !ids.iter().all(|id| selectable.contains(id)) {
            narration_feedback.reveal.set(None);
            return;
        }
        let first = ids[0].clone();
        timeline_minimized.set(false);
        selection.ids.set(ids.into_iter().take(512).collect());
        let mut primary = selected_clip_signal;
        primary.set(first.clone());
        narration_feedback.reveal.set(None);
        let target = serde_json::to_string(&timeline_clip_element_id(&first)).unwrap_or_default();
        let _ = document::eval(&format!(
            "requestAnimationFrame(()=>requestAnimationFrame(()=>{{const clip=document.getElementById({target});if(clip)clip.scrollIntoView({{block:'nearest',inline:'nearest',behavior:'instant'}});}}));"
        ));
    });
    let on_select = use_callback(move |id: String| {
        if id.is_empty() {
            selection.ids.set(Vec::new());
        } else if !selection.ids.peek().contains(&id) {
            let allowed = session
                .peek()
                .as_ref()
                .is_some_and(|s| s.project.selectable_timeline_ids().contains(&id));
            selection.ids.set(if allowed {
                vec![id.clone()]
            } else {
                Vec::new()
            });
        }
        on_select.call(id);
    });
    let zoom_index = use_signal(|| 0usize);
    let timeline_scroll_left = use_signal(|| 0.0f64);
    let timeline_viewport_width = use_signal(|| 820.0f64);
    let timeline_scroll_width = use_signal(|| 820.0f64);
    let mut previous_expanded = use_signal(|| false);
    use_effect(move || {
        let expanded = timeline_expanded();
        if *previous_expanded.peek() == expanded {
            return;
        }
        previous_expanded.set(expanded);
        spawn(async move {
            next_animation_frame().await;
            if timeline_expanded() != expanded {
                return;
            }
            if let Some(button) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.get_element_by_id("timeline-expand-toggle"))
                .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
            {
                let _ = button.focus();
            }
            sync_editor_timeline_scroll_metrics(
                timeline_scroll_left,
                timeline_viewport_width,
                timeline_scroll_width,
            );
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
    let fallback_map=use_hook(||TimelineTimeMap::new(&project));
    let map_cache=use_memo(move || {
        let active=session.read();
        let map=active.as_ref().map(|active|TimelineTimeMap::new(&active.project)).unwrap_or_else(||fallback_map.clone());
        let wire=serde_json::to_string(&map).unwrap_or_default();
        (std::rc::Rc::new(map),wire)
    });
    let cached_map=map_cache.read();
    let time_map=&cached_map.0;
    let time_map_wire=cached_map.1.clone();
    let display_duration_seconds=time_map.display_duration() as f64/f64::from(ticks_per_second.max(1));
    let current_seconds = playhead_seconds().clamp(0.0, duration_seconds);
    let playhead_percent = if duration_seconds > 0.0 {
        time_map.percent_seconds(current_seconds)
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
    let selection_count = selection.ids.read().len();
    let can_split = can_split && selection_count <= 1;
    // Mirrors `SetTrackSpeed`, which retimes the Video and Image clips of a
    // Screen track. Created projects often hold only stills on the main track,
    // so counting just Video assets left the speed control permanently disabled.
    let is_speed_visual = |clip: &kelios_project::TimelineClip| {
        project.assets.iter().any(|asset| {
            asset.id == clip.asset_id && matches!(asset.kind, AssetKind::Video | AssetKind::Image)
        })
    };
    let video_track = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Screen && track.clips.iter().any(is_speed_visual));
    let video_track_id = video_track.map(|track| track.id.clone());
    let track_speed = video_track.and_then(|track| {
        let mut speeds = track
            .clips
            .iter()
            .filter(|clip| is_speed_visual(clip))
            .map(|clip| clip.speed_milli);
        let first = speeds.next()?;
        (speeds.all(|speed| speed == first) && project.whole_track_speed_is_uniform(first)).then_some(first)
    });
    let can_delete_selected = project
        .tracks
        .iter()
        .any(|track| track.clips.iter().any(|clip| clip.id == selected_clip))
        || project
            .transcripts
            .iter()
            .flat_map(|t| &t.segments)
            .any(|s| format!("caption-segment:{}", s.id) == selected_clip);
    let delete_clip_id = selected_clip.clone();
    let can_delete_selected = can_delete_selected || selection_count > 1;
    let drag_snapshot = dragging_clip.read().clone().filter(|drag| drag.active);
    let trim_readout = timeline_selection::trim_readout().or_else(|| {
        drag_snapshot.as_ref().and_then(|drag| match drag.kind {
            TimelineClipDragKind::TrimStart => Some((
                true,
                drag.proposed_start_ticks,
                drag.proposed_duration_ticks,
            )),
            TimelineClipDragKind::TrimEnd => Some((
                false,
                drag.proposed_start_ticks
                    .saturating_add(drag.proposed_duration_ticks),
                drag.proposed_duration_ticks,
            )),
            TimelineClipDragKind::Move => None,
        })
    });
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
        (timeline_scroll_left() / content_pixels * display_duration_seconds).clamp(0.0, display_duration_seconds);
    let visible_end_seconds = ((timeline_scroll_left() + content_viewport_pixels) / content_pixels
        * display_duration_seconds)
        .clamp(visible_start_seconds, display_duration_seconds);
    let ruler_interval = nice_timeline_interval(display_duration_seconds * 90.0 / content_pixels);
    let first_tick = ((visible_start_seconds / ruler_interval).floor() as i64 - 1).max(0) as u64;
    let last_tick = ((visible_end_seconds / ruler_interval).ceil() as u64 + 1)
        .min((display_duration_seconds / ruler_interval).ceil() as u64);
    let show_milliseconds = ruler_interval < 1.0;
    let mut ruler_ticks = Vec::with_capacity((last_tick.saturating_sub(first_tick) + 1) as usize);
    for tick in first_tick..=last_tick {
        let seconds = (tick as f64 * ruler_interval).min(display_duration_seconds);
        let left = seconds * 100.0 / display_duration_seconds.max(f64::EPSILON);
        let playback_seconds=time_map.timeline(seconds*f64::from(ticks_per_second.max(1)))/f64::from(ticks_per_second.max(1));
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
            fmt_timeline_time(playback_seconds, show_milliseconds),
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
    let ruler_step_percent = ruler_interval * 100.0 / display_duration_seconds.max(f64::EPSILON);

    let toolbar_signals = ToolbarSignals {
        timeline_expanded,
        timeline_minimized,
        density_preference,
        window_maximized,
        playing,
        playhead_seconds,
        session,
        busy,
        error,
        can_undo,
        can_redo,
        selected_clip_signal,
        magnetic_snapping,
        speed_menu_open,
        speed_busy,
        zoom_index,
        timeline_scroll_left,
        timeline_viewport_width,
        timeline_scroll_width,
    };
    let toolbar_model = ToolbarModel {
        selected_clip: selected_clip.clone(),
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
    };
    let ruler_signals = RulerSignals {
        scrubbing,
        scrub,
        magnetic_snapping,
    };
    let ruler_model = RulerModel {
        time_map:time_map.clone(),
        ticks_per_second,
        frame_rate_numerator,
        frame_rate_denominator,
        ruler_step_percent,
        ruler_ticks,
        trim_readout,
        snap_target: drag_snapshot.as_ref().and_then(|drag| drag.snap_target),
    };

    rsx! {
        section { class: format!(
                "editor-timeline{}{}{}{}",
                if timeline_expanded() { " expanded" } else { "" },
                if speed_menu_open() { " menu-open" } else { "" },
                if timeline_minimized() { " minimized" } else { "" },
                if compact {" compact"}else{""},
            ),
            id: "editor-timeline",
            "data-timeline-time-map":time_map_wire,
            role:if timeline_expanded(){"dialog"}else{"region"},
            aria_modal:timeline_expanded().then_some("true"),
            aria_label:if timeline_expanded(){"Expanded timeline"}else{"Timeline"},
            tabindex:"-1",
            style: "--playhead-position: {playhead_percent:.5}%;",
            ontransitionend:move |_| {
                sync_editor_timeline_scroll_metrics(timeline_scroll_left,timeline_viewport_width,timeline_scroll_width);
                position_editor_camera_overlay();
            },
            onclick: move |_| {
                if !timeline_selection::consume_click() {
                    on_select.call(String::new());
                }
            },
            onkeydown:move |event| {
                if event.key()==Key::Escape {
                    event.stop_propagation();timeline_selection::cancel();
                    if timeline_expanded(){event.prevent_default();let transition=capture_editor_layout_transition("#editor-timeline");speed_menu_open.set(false);timeline_expanded.set(false);animate_editor_layout_transition(transition);}
                }else if timeline_expanded() && event.key()==Key::Tab && trap_expanded_timeline_focus(event.modifiers().shift()) {event.prevent_default();event.stop_propagation();}
            },
            {render_timeline_toolbar(&project,toolbar_signals,toolbar_model)}
            div {
                id: "editor-timeline-scroll",
                class: if timeline_selection::marquee_active() {
                    "timeline-scroll marquee-selecting"
                } else {
                    "timeline-scroll"
                },
                inert:timeline_minimized().then_some(""),
                aria_hidden:timeline_minimized(),
                onscroll: move |_| {
                    sync_editor_timeline_scroll_metrics(
                        timeline_scroll_left,
                        timeline_viewport_width,
                        timeline_scroll_width,
                    );
                    timeline_selection::refresh_marquee_on_scroll();
                },
                onpointerdown: move |event| {
                    timeline_selection::begin_marquee(&event);
                },
                onpointermove: move |event| {
                    timeline_selection::move_marquee(&event);
                },
                onpointerup: move |event| {
                    timeline_selection::finish_marquee(&event, true);
                },
                onpointercancel: move |event| {
                    timeline_selection::finish_marquee(&event, false);
                },
                onlostpointercapture: move |event| {
                    timeline_selection::finish_marquee(&event, false);
                },
                div {
                    class: "timeline-grid",
                    style: "width: {timeline_width_percent:.0}%;",
                    div { class: "timeline-ruler-label" }
                    {render_timeline_ruler(ruler_signals,ruler_model)}
                    div { class: "timeline-ruler-add-spacer" }
                    pauses::TimelinePauses {project:project.clone(),session,busy,error,can_undo,can_redo,playing,playhead_seconds,edit:pause_edit}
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
                if let Some((left, top, width, height)) = timeline_selection::marquee_rect() {
                    div {
                        class: "timeline-marquee-selection",
                        style: format!("left: {left:.1}px; top: {top:.1}px; width: {width:.1}px; height: {height:.1}px;"),
                        aria_hidden: "true",
                    }
                }
            }
        }
    }
}
