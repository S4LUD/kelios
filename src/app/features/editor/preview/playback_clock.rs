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
    // Covers history, AI application and other project replacement paths,
    // not only edits dispatched through the ordinary mutation queue.
    use_effect(move || {
        let duration = session
            .read()
            .as_ref()
            .map(|active| active.project.duration_seconds())
            .unwrap_or_default();
        if duration == 0.0 || *playback_playhead.peek() > duration {
            playback_playhead.set(duration);
            playback_clock.set(false);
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
            let mut clock_timeline = playback_playhead();
            let mut observed_playhead = clock_timeline;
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
                    observed_playhead = requested;
                    let inserted_transition = session.peek().as_ref().is_some_and(|active| {
                        let ticks=(clock_timeline*f64::from(active.project.timebase.ticks_per_second)) as u64;
                        active.project.tracks.iter().filter(|track|track.kind==TrackKind::Screen).flat_map(|track|&track.clips).any(|clip| {
                            let end=clip.timeline_start_ticks.saturating_add(clip.duration_ticks);
                            clip.transition_out.is_some_and(|effect|effect.inserted&&ticks>=end&&ticks<end.saturating_add(effect.duration_ticks))
                        })
                    });
                    let timeline = (!inserted_transition).then(sync_editor_playhead_position).flatten().unwrap_or_else(|| {
                        let timeline = (clock_timeline + elapsed).min(playback_duration);
                        playback_playhead.set(timeline);
                        if timeline >= playback_duration {
                            playback_clock.set(false);
                        }
                        timeline
                    });
                    clock_timeline = timeline;
                    if timeline >= playback_duration {
                        playback_playhead.set(playback_duration);
                        playback_clock.set(false);
                        sync_editor_preview_audio(playback_duration, false, false);
                        if let Some(media) = editor_preview_media() {
                            let _ = media.pause();
                        }
                    } else {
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
                    if let Some(next_timeline) =
                        advance_editor_visual_boundary(timeline, playback_video_slot)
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
                            apply_editor_caption_overlay(project, playback_playhead());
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
