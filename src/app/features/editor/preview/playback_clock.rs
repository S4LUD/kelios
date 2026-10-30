use super::*;

pub(super) fn use_native_preview(
    session: Signal<Option<EditorSessionInfo>>,
    read_only: bool,
    has_transitions: bool,
    has_filters: bool,
    has_ambient: bool,
) {
    let mut native_editor = use_signal(|| None::<document::Eval>);
    use_effect(use_reactive!(|(
        read_only,
        has_transitions,
        has_filters,
        has_ambient,
    )| {
        let revision = session
            .read()
            .as_ref()
            .and_then(|s| s.edit_revision.clone());
        let current = *native_editor.peek();
        let current = current.unwrap_or_else(|| {
            let current = document::eval(include_str!(
                "../../../../../assets/native-editor-preview.js"
            ));
            native_editor.set(Some(current));
            current
        });
        let _=current.send(serde_json::json!({"enabled":!read_only&&!has_transitions&&!has_filters&&!has_ambient,"revision":revision}));
    }));
    use_drop(move || {
        if let Some(current) = *native_editor.peek() {
            let _ = current.send(serde_json::json!({"stop":true}));
        }
    });
}

pub(super) type TimelineMetadata = Memo<
    Option<(
        Vec<kelios_project::InteractionEvent>,
        Option<kelios_project::AutoZoomPlan>,
    )>,
>;

// Empty projects are valid. Rewriting an unchanged stopped clock would notify
// EditorWindow's preview-session effect, which publishes a session and runs
// this reconciliation again before the browser can paint or handle input.
fn reconcile_preview_duration(
    duration: f64,
    mut playing: Signal<bool>,
    mut playhead: Signal<f64>,
) -> bool {
    let current = *playhead.peek();
    if duration != 0.0 && current <= duration { return false; }
    let moved = current != duration;
    let stopped = *playing.peek();
    if moved { playhead.set(duration); }
    if stopped { playing.set(false); }
    moved || stopped
}

/// Runs in the preview owner's scope so playback work survives toolbar changes.
pub(super) fn use_preview_clock(
    session: Signal<Option<EditorSessionInfo>>,
    playing: Signal<bool>,
    playhead_seconds: Signal<f64>,
    active_video_slot: Signal<bool>,
    element_drag: Signal<Option<PreviewElementDrag>>,
    read_only: bool,
) -> TimelineMetadata {
    let timeline_metadata = use_memo(move || {
        session.read().as_ref().map(|active| {
            (
                active.project.timeline_recording_interactions(),
                active.project.timeline_auto_zoom(),
            )
        })
    });
    let mut playback_clock = playing;
    let mut playback_playhead = playhead_seconds;
    let pause_map=use_memo(move ||session.read().as_ref().map(|active|active.project.pause_map()).unwrap_or_default());
    // Covers history, AI application and other project replacement paths,
    // not only edits dispatched through the ordinary mutation queue.
    use_effect(move || {
        let duration = session
            .read()
            .as_ref()
            .map(|active| active.project.duration_seconds())
            .unwrap_or_default();
        if reconcile_preview_duration(duration, playback_clock, playback_playhead) {
            seek_editor_media_to_timeline(duration, false);
            sync_editor_playback_readouts(duration, duration);
        }
    });
    let playback_video_slot = active_video_slot;
    let mut playback_camera_layout = use_signal(|| usize::MAX);
    use_future(move || {
        async move {
            let mut last_frame_ms = js_sys::Date::now();
            let mut last_stage_size = None;
            let mut last_viewport_width = None;
            let mut last_overlay_membership = Vec::<String>::new();
            let mut last_main_membership = None::<Option<String>>;
            let mut clock_timeline = playback_playhead();
            let mut observed_playhead = clock_timeline;
            let mut pause_clock=PausePreviewClock::default();
            let mut previous_hold=None::<String>;
            loop {
                let viewport_width = web_sys::window()
                    .and_then(|w| w.inner_width().ok())
                    .and_then(|v| v.as_f64());
                if viewport_width != last_viewport_width {
                    last_viewport_width = viewport_width;
                    position_editor_assistant_panel();
                }
                if playback_clock() {
                    next_animation_frame().await;
                    // A speed edit or pause can stop playback while this frame
                    // is pending. Do not overwrite its restored playhead using
                    // media attributes from the previous timeline.
                    if !playback_clock() {
                        last_frame_ms = js_sys::Date::now();
                        continue;
                    }
                    if editor_replay_pending() {
                        last_frame_ms = js_sys::Date::now();
                        clock_timeline = playback_playhead();
                        observed_playhead = clock_timeline;
                        continue;
                    }
                    let stage_size = web_sys::window()
                        .and_then(|window| window.document())
                        .and_then(|document| document.get_element_by_id("editor-preview-stage"))
                        .map(|stage| {
                            let canvas = stage
                                .query_selector("#editor-preview-canvas")
                                .ok()
                                .flatten();
                            let bounds = stage.get_bounding_client_rect();
                            (
                                bounds.width(),
                                bounds.height(),
                                canvas
                                    .as_ref()
                                    .and_then(|canvas| canvas.get_attribute("data-canvas-aspect")),
                                canvas
                                    .as_ref()
                                    .and_then(|canvas| canvas.get_attribute("data-source-aspect")),
                                canvas
                                    .and_then(|canvas| canvas.get_attribute("data-canvas-padding")),
                            )
                        });
                    if stage_size != last_stage_size {
                        last_stage_size = stage_size;
                        position_editor_assistant_panel();
                        position_editor_camera_overlay();
                    }
                    let now_ms = js_sys::Date::now();
                    let elapsed = ((now_ms - last_frame_ms) / 1_000.0).clamp(0.0, 0.1);
                    last_frame_ms = now_ms;
                    let playback_duration = session
                        .read()
                        .as_ref()
                        .map(|active| active.project.duration_seconds())
                        .unwrap_or_default();
                    let requested = *playback_playhead.peek();
                    if requested != observed_playhead {
                        clock_timeline = requested;
                    }
                    let inserted_transition = session.peek().as_ref().is_some_and(|active| {
                        let ticks=(clock_timeline*f64::from(active.project.timebase.ticks_per_second)) as u64;
                        active.project.tracks.iter().filter(|track|track.kind==TrackKind::Screen).flat_map(|track|&track.clips).any(|clip| {
                            let end=clip.timeline_start_ticks.saturating_add(clip.duration_ticks);
                            clip.transition_out.is_some_and(|effect|effect.inserted&&ticks>=end&&ticks<end.saturating_add(effect.duration_ticks))
                        })
                    });
                    let map=pause_map.peek().clone();
                    let (media_timeline,timeline,holding,finished)=if map.spans.is_empty() {
                        pause_clock=PausePreviewClock::default();
                        if editor_timeline_holding(){publish_pause_clock(&map,requested,requested,None);}
                        let media=(!inserted_transition).then(sync_editor_playhead_position).flatten();
                        let time=advance_playback_clock(media,clock_timeline,elapsed).min(playback_duration);
                        (media,time,None,time>=playback_duration)
                    }else{
                        let (time,output,holding)=pause_clock.advance(&map,requested,pause_seek_serial(),elapsed);
                        publish_pause_clock(&map,output,time,holding);
                        (None,time,holding,output>=map.output_duration_ticks as f64/f64::from(map.ticks_per_second))
                    };
                    let hold_id=holding.map(|index|map.spans[index].id.clone());
                    let entering=hold_id.is_some()&&hold_id!=previous_hold;
                    let leaving=hold_id.is_none()&&previous_hold.is_some();
                    previous_hold=hold_id;
                    if media_timeline.is_none() && *playback_playhead.peek()!=timeline {
                        playback_playhead.set(timeline);
                    }
                    clock_timeline = timeline;
                    observed_playhead=if map.spans.is_empty(){requested}else{timeline};
                    if finished {
                        playback_playhead.set(playback_duration);
                        playback_clock.set(false);
                        sync_editor_preview_audio(playback_duration, false, false);
                        if let Some(media) = editor_preview_media() {
                            let _ = media.pause();
                        }
                    } else if holding.is_some() {
                        pause_media();
                        if entering {seek_editor_media_to_timeline(timeline,false);}
                        release_pause_frame(timeline);
                        sync_editor_preview_audio(timeline,false,entering);
                    } else {
                        if leaving {seek_editor_media_to_timeline(timeline,true);}
                        // The master audio clock suppresses video timeupdate handling.
                        // Schedule every audio lane from the live clock regardless of
                        // which media element currently supplies that clock.
                        sync_editor_preview_audio(timeline, true, false);
                    }
                    sync_editor_playback_readouts(timeline, playback_duration);
                    let camera_layout = session
                        .read()
                        .as_ref()
                        .map(|active| {
                            let ranges = editor_camera_playback::layout_ranges(&active.project);
                            editor_camera_playback::active_layout(&ranges, timeline)
                        })
                        .unwrap_or(usize::MAX);
                    if playback_camera_layout() != camera_layout {
                        playback_camera_layout.set(camera_layout);
                        playback_playhead.set(timeline);
                    }
                    if let Some(next_timeline) = (!editor_timeline_holding()).then(||
                        advance_editor_visual_boundary(timeline, playback_video_slot)).flatten()
                    {
                        playback_playhead.set(next_timeline);
                    } else {
                        sync_editor_preview_video(timeline);
                    }
                    let active = session.read();
                    if let Some(project) = active.as_ref().map(|active| &active.project) {
                        apply_editor_caption_overlay(project, timeline);
                        let ticks_per_second = project.timebase.ticks_per_second.max(1);
                        let timeline_ticks =
                            (timeline.max(0.0) * f64::from(ticks_per_second)).round() as u64;
                        let main = project.tracks.iter().filter(|track|track.kind==TrackKind::Screen)
                            .flat_map(|track|&track.clips).find(|clip|timeline_ticks>=clip.timeline_start_ticks
                                && timeline_ticks<clip.timeline_start_ticks.saturating_add(clip.duration_ticks)
                                    .saturating_add(clip.transition_out.filter(|effect|effect.inserted).map_or(0,|effect|effect.duration_ticks)))
                            .map(|clip|clip.id.clone());
                        if last_main_membership.as_ref()!=Some(&main) {
                            last_main_membership=Some(main);
                            playback_playhead.set(timeline);
                        }
                        let membership = project
                            .tracks
                            .iter()
                            .filter(|track| {
                                matches!(track.kind, TrackKind::Media | TrackKind::Stickers)
                                    && !track.muted
                            })
                            .flat_map(|track| &track.clips)
                            .filter(|clip| {
                                preview_overlay_active(
                                    clip.timeline_start_ticks,
                                    clip.duration_ticks,
                                    timeline_ticks,
                                )
                            })
                            .map(|clip| clip.id.clone())
                            .collect::<Vec<_>>();
                        if membership != last_overlay_membership {
                            last_overlay_membership = membership;
                            playback_playhead.set(timeline);
                        }
                        sync_preview_element_overlays(
                            project,
                            timeline_ticks,
                            element_drag.peek().as_ref(),
                            !read_only,
                        );
                        let mapped = timeline_metadata.read();
                        if let Some((interactions, plan)) = mapped
                            .as_ref()
                            .filter(|_| project.recording_source_time_at(timeline_ticks).is_some())
                        {
                            apply_editor_auto_zoom(plan.as_ref(), ticks_per_second, timeline);
                            apply_editor_pointer_overlay(
                                project.pointer_overlay,
                                project.baked_cursor,
                                project.cursor_size_percent,
                                interactions,
                                plan.as_ref(),
                                ticks_per_second,
                                timeline,
                            );
                        } else {
                            apply_editor_auto_zoom(None, ticks_per_second, 0.0);
                            apply_editor_pointer_overlay(
                                false,
                                project.baked_cursor,
                                project.cursor_size_percent,
                                &project.interactions,
                                None,
                                ticks_per_second,
                                0.0,
                            );
                        }
                    }
                } else {
                    let map=pause_map.peek().clone();
                    if !map.spans.is_empty() {
                        let (time,output,hold)=pause_clock.advance(&map,*playback_playhead.peek(),pause_seek_serial(),0.0);
                        publish_pause_clock(&map,output,time,hold);
                        if hold.is_some(){
                            pause_media();
                            if *playback_playhead.peek()!=time {playback_playhead.set(time);seek_editor_media_to_timeline(time,false);}
                            release_pause_frame(time);
                        }
                    }else {
                        pause_clock=PausePreviewClock::default();
                        if editor_timeline_holding(){publish_pause_clock(&map,0.0,*playback_playhead.peek(),None);}
                    }
                    clock_timeline = playback_playhead();
                    observed_playhead = clock_timeline;
                    last_frame_ms = js_sys::Date::now();
                    let stage_size = web_sys::window()
                        .and_then(|window| window.document())
                        .and_then(|document| document.get_element_by_id("editor-preview-stage"))
                        .map(|stage| {
                            let canvas = stage
                                .query_selector("#editor-preview-canvas")
                                .ok()
                                .flatten();
                            let bounds = stage.get_bounding_client_rect();
                            (
                                bounds.width(),
                                bounds.height(),
                                canvas
                                    .as_ref()
                                    .and_then(|canvas| canvas.get_attribute("data-canvas-aspect")),
                                canvas
                                    .as_ref()
                                    .and_then(|canvas| canvas.get_attribute("data-source-aspect")),
                                canvas
                                    .and_then(|canvas| canvas.get_attribute("data-canvas-padding")),
                            )
                        });
                    if stage_size != last_stage_size {
                        last_stage_size = stage_size;
                        position_editor_assistant_panel();
                        position_editor_camera_overlay();
                        let active = session.read();
                        if let Some(project) = active.as_ref().map(|active| &active.project) {
                            let ticks_per_second = project.timebase.ticks_per_second.max(1);
                            let timeline_ticks = (playback_playhead().max(0.0)
                                * f64::from(ticks_per_second))
                            .round() as u64;
                            let active_recording =
                                project.recording_source_time_at(timeline_ticks).is_some();
                            let mapped = timeline_metadata.read();
                            let mapped_interactions = mapped
                                .as_ref()
                                .map(|value| value.0.as_slice())
                                .unwrap_or(&project.interactions);
                            let mapped_plan = mapped.as_ref().and_then(|value| value.1.as_ref());
                            apply_editor_pointer_overlay(
                                active_recording && project.pointer_overlay,
                                project.baked_cursor,
                                project.cursor_size_percent,
                                mapped_interactions,
                                mapped_plan,
                                ticks_per_second,
                                playback_playhead(),
                            );
                        }
                    }
                    if let Some(active) = session.peek().as_ref() {
                        // Captions follow paused seeks even when there is no
                        // video decoder (images/gaps) or the layout is unchanged.
                        apply_editor_caption_overlay(&active.project, clock_timeline);
                        let ticks = (playback_playhead().max(0.0)
                            * f64::from(active.project.timebase.ticks_per_second.max(1)))
                        .round() as u64;
                        sync_preview_element_overlays(
                            &active.project,
                            ticks,
                            element_drag.peek().as_ref(),
                            !read_only,
                        );
                    }
                    // Keep canvas, captions and pointer geometry synchronized
                    // with each layout-animation frame even while paused.
                    // Geometry writes above still run only when sizes change.
                    next_animation_frame().await;
                }
            }
        }
    });
    let _camera_layout_revision = playback_camera_layout();
    timeline_metadata
}

#[cfg(test)]
mod duration_tests {
    use super::*;
    use std::{cell::{Cell, RefCell}, rc::Rc};

    #[derive(Default)]
    struct Fixture {
        playing: RefCell<Option<Signal<bool>>>,
        playhead: RefCell<Option<Signal<f64>>>,
        duration: RefCell<Option<Signal<f64>>>,
        reconciliations: Cell<usize>,
    }

    fn clock_fixture() -> Element {
        let state = consume_context::<Rc<Fixture>>();
        let playing = use_signal(|| false);
        let playhead = use_signal(|| 0.0);
        let duration = use_signal(|| 0.0);
        let mut preview_duration = use_signal(|| 0.0);
        *state.playing.borrow_mut() = Some(playing);
        *state.playhead.borrow_mut() = Some(playhead);
        *state.duration.borrow_mut() = Some(duration);
        // EditorWindow republishes the preview session when playback changes.
        use_effect(move || {
            let _playing = playing();
            preview_duration.set(duration());
        });
        use_effect(move || {
            let count = state.reconciliations.get() + 1;
            state.reconciliations.set(count);
            assert!(count < 16, "Empty preview must settle instead of starving browser input");
            reconcile_preview_duration(preview_duration(), playing, playhead);
        });
        rsx! { button { "Import media" } }
    }

    #[test]
    fn empty_preview_settles_and_repeated_session_refreshes_do_not_restart_the_clock() {
        let state = Rc::new(Fixture::default());
        let mut dom = dioxus::dioxus_core::VirtualDom::new(clock_fixture);
        dom.provide_root_context(state.clone());
        dom.rebuild_in_place();
        dom.process_events();
        assert!(state.reconciliations.get() <= 2);
        let mut duration = state.duration.borrow().unwrap();
        for _ in 0..3 {
            dom.in_runtime(|| duration.set(0.0));
            dom.process_events();
        }
        assert!(state.reconciliations.get() <= 5);
    }

    #[test]
    fn shrinking_a_timeline_stops_and_clamps_once_then_can_grow_and_play_again() {
        let state = Rc::new(Fixture::default());
        let mut dom = dioxus::dioxus_core::VirtualDom::new(clock_fixture);
        dom.provide_root_context(state.clone());
        dom.rebuild_in_place();
        dom.process_events();
        let mut duration = state.duration.borrow().unwrap();
        let mut playing = state.playing.borrow().unwrap();
        let mut playhead = state.playhead.borrow().unwrap();
        dom.in_runtime(|| { duration.set(5.0); playhead.set(4.0); playing.set(true); });
        dom.process_events();
        dom.in_runtime(|| { assert!(playing()); assert_eq!(playhead(), 4.0); duration.set(2.0); });
        dom.process_events();
        dom.in_runtime(|| { assert!(!playing()); assert_eq!(playhead(), 2.0); duration.set(0.0); });
        dom.process_events();
        dom.in_runtime(|| { assert!(!playing()); assert_eq!(playhead(), 0.0); duration.set(10.0); });
        dom.process_events();
        dom.in_runtime(|| { playhead.set(1.0); playing.set(true); });
        dom.process_events();
        dom.in_runtime(|| { assert!(playing()); assert_eq!(playhead(), 1.0); });
    }
}
