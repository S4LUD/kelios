use super::*;

#[component]
pub(super) fn EditorPreview(
    project: ProjectManifest,
    selected_clip: String,
    asset_paths: Vec<EditorAssetPath>,
    playing: Signal<bool>,
    playhead_seconds: Signal<f64>,
) -> Element {
    let playing = playing;
    let playhead_seconds = playhead_seconds;
    let active_video_slot = use_signal(|| true);
    let preview_aspect_ratio = use_signal(|| 16.0 / 9.0);
    let playback_clock = playing;
    let mut playback_playhead = playhead_seconds;
    let playback_video_slot = active_video_slot;
    let camera_layout_ranges = editor_camera_playback::layout_ranges(&project);
    let playback_auto_zoom = project.auto_zoom.clone();
    let playback_ticks_per_second = project.timebase.ticks_per_second;
    let playback_interactions = project.interactions.clone();
    let playback_pointer_overlay = project.pointer_overlay;
    let playback_baked_cursor = project.baked_cursor;
    let mut playback_camera_layout = use_signal(|| usize::MAX);
    use_future(move || {
        let camera_layout_ranges = camera_layout_ranges.clone();
        let playback_auto_zoom = playback_auto_zoom.clone();
        let playback_interactions = playback_interactions.clone();
        async move {
            loop {
                if playback_clock() {
                    next_animation_frame().await;
                    if let Some(timeline) = sync_editor_playhead_position() {
                        let camera_layout =
                            editor_camera_playback::active_layout(&camera_layout_ranges, timeline);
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
                        apply_editor_auto_zoom(
                            playback_auto_zoom.as_ref(),
                            playback_ticks_per_second,
                            timeline,
                        );
                        apply_editor_pointer_overlay(
                            playback_pointer_overlay,
                            playback_baked_cursor,
                            &playback_interactions,
                            playback_auto_zoom.as_ref(),
                            playback_ticks_per_second,
                            timeline,
                        );
                    }
                } else {
                    sleep_ms(50).await;
                }
            }
        }
    });
    let _camera_layout_revision = playback_camera_layout();
    let _ = selected_clip;
    let ticks_per_second = f64::from(project.timebase.ticks_per_second.max(1));
    let timeline_seconds = playhead_seconds().clamp(0.0, project.duration_seconds());
    let timeline_ticks = (timeline_seconds * ticks_per_second).round() as u64;
    let visual_track = project
        .tracks
        .iter()
        .find(|track| {
            track.kind == TrackKind::Screen
                && track.clips.iter().any(|clip| {
                    project.assets.iter().any(|asset| {
                        asset.id == clip.asset_id
                            && matches!(asset.kind, AssetKind::Video | AssetKind::Image)
                    })
                })
        })
        .or_else(|| {
            project.tracks.iter().find(|track| {
                track.clips.iter().any(|clip| {
                    project.assets.iter().any(|asset| {
                        asset.id == clip.asset_id
                            && matches!(asset.kind, AssetKind::Video | AssetKind::Image)
                    })
                })
            })
        });
    let mut visual_clips = visual_track
        .map(|track| track.clips.iter().collect::<Vec<_>>())
        .unwrap_or_default();
    visual_clips.sort_by_key(|clip| clip.timeline_start_ticks);
    let preview_clip = visual_clips
        .iter()
        .copied()
        .find(|clip| {
            timeline_ticks >= clip.timeline_start_ticks
                && timeline_ticks
                    < clip
                        .timeline_start_ticks
                        .saturating_add(clip.duration_ticks)
        })
        .or_else(|| {
            (timeline_ticks >= project.duration_ticks)
                .then(|| visual_clips.last().copied())
                .flatten()
        });
    let preview_seek = preview_clip.and_then(|clip| {
        let asset = project
            .assets
            .iter()
            .find(|asset| asset.id == clip.asset_id)?;
        let path = asset_paths
            .iter()
            .find(|location| location.asset_id == asset.id)
            .map(|location| location.path.as_str())?;
        Some((
            clip.id.clone(),
            convert_file_src(path),
            clip.timeline_start_ticks as f64 / ticks_per_second,
            clip.timeline_start_ticks
                .saturating_add(clip.duration_ticks) as f64
                / ticks_per_second,
            clip.source_start_ticks as f64 / ticks_per_second,
        ))
    });
    let effect_auto_zoom = project.auto_zoom.clone();
    let effect_interactions = project.interactions.clone();
    let effect_pointer_overlay = project.pointer_overlay;
    let effect_baked_cursor = project.baked_cursor;
    let effect_ticks_per_second = project.timebase.ticks_per_second;
    use_effect(move || {
        let timeline = playhead_seconds();
        let Some((clip_id, source, timeline_start, timeline_end, source_start)) =
            preview_seek.as_ref()
        else {
            return;
        };
        let Some(media) = editor_preview_media() else {
            return;
        };
        if media.get_attribute("data-clip-id").as_deref() != Some(clip_id.as_str())
            || media.get_attribute("src").as_deref() != Some(source.as_str())
        {
            return;
        }
        let desired_source =
            *source_start + timeline.clamp(*timeline_start, *timeline_end) - *timeline_start;
        if (media.current_time() - desired_source).abs() > 0.08 {
            media.set_current_time(desired_source.max(0.0));
        }
        if playing() && media.paused() && !media.ended() {
            let _ = media.play();
        }
        apply_editor_auto_zoom(
            effect_auto_zoom.as_ref(),
            effect_ticks_per_second,
            timeline,
        );
        apply_editor_pointer_overlay(
            effect_pointer_overlay,
            effect_baked_cursor,
            &effect_interactions,
            effect_auto_zoom.as_ref(),
            effect_ticks_per_second,
            timeline,
        );
    });
    let Some(clip) = preview_clip else {
        return rsx! {
            section { class: "editor-preview editor-preview-empty",
                p { "No visual track is available for preview." }
            }
        };
    };
    let next_visual_clip = visual_clips
        .iter()
        .position(|candidate| candidate.id == clip.id)
        .and_then(|index| visual_clips.get(index + 1))
        .copied();
    let has_next_visual_clip = next_visual_clip.is_some();
    let Some(asset) = project
        .assets
        .iter()
        .find(|asset| asset.id == clip.asset_id)
    else {
        return rsx! {
            section { class: "editor-preview editor-preview-empty",
                p { "The selected media is unavailable." }
            }
        };
    };
    let Some(path) = asset_paths
        .iter()
        .find(|location| location.asset_id == asset.id)
        .map(|location| location.path.as_str())
    else {
        return rsx! {
            section { class: "editor-preview editor-preview-empty",
                p { "The selected media path is unavailable." }
            }
        };
    };
    let source = convert_file_src(path);
    let visual = clip.visual;
    let auto_zoom = project
        .auto_zoom
        .as_ref()
        .map(|plan| plan.transform_at(timeline_ticks))
        .unwrap_or_default();
    let auto_zoom_transition = project.auto_zoom.as_ref().map_or("", |_| {
        "transition: clip-path 120ms ease, opacity 120ms ease, transform 0ms;"
    });
    let annotation_style = format!(
        "clip-path: inset({:.2}% {:.2}% {:.2}% {:.2}%); opacity: {:.3}; transform-origin: 50% 50%; transform: translate({:.2}%, {:.2}%) scale({:.5});",
        visual.crop_top as f64 / 100.0,
        visual.crop_right as f64 / 100.0,
        visual.crop_bottom as f64 / 100.0,
        visual.crop_left as f64 / 100.0,
        visual.opacity_milli as f64 / 1_000.0,
        visual.position_x_milli as f64 / 10.0,
        visual.position_y_milli as f64 / 10.0,
        visual.scale_milli as f64 / 1_000.0,
    );
    let media_style = format!(
        "{auto_zoom_transition} clip-path: inset({:.2}% {:.2}% {:.2}% {:.2}%); opacity: {:.3}; transform-origin: {:.3}% {:.3}%; transform: translate({:.2}%, {:.2}%) scale({:.5});",
        visual.crop_top as f64 / 100.0,
        visual.crop_right as f64 / 100.0,
        visual.crop_bottom as f64 / 100.0,
        visual.crop_left as f64 / 100.0,
        visual.opacity_milli as f64 / 1_000.0,
        auto_zoom.focus_x * 100.0,
        auto_zoom.focus_y * 100.0,
        visual.position_x_milli as f64 / 10.0,
        visual.position_y_milli as f64 / 10.0,
        visual.scale_milli as f64 / 1_000.0 * auto_zoom.scale,
    );
    let clip_timeline_start = clip.timeline_start_ticks as f64 / ticks_per_second;
    let clip_timeline_end = clip
        .timeline_start_ticks
        .saturating_add(clip.duration_ticks) as f64
        / ticks_per_second;
    let clip_source_start = clip.source_start_ticks as f64 / ticks_per_second;
    let project_duration = project.duration_seconds();
    let next_video_preview = next_visual_clip.and_then(|next_clip| {
        let next_asset = project
            .assets
            .iter()
            .find(|asset| asset.id == next_clip.asset_id && asset.kind == AssetKind::Video)?;
        let next_path = asset_paths
            .iter()
            .find(|location| location.asset_id == next_asset.id)
            .map(|location| location.path.as_str())?;
        let next_visual = next_clip.visual;
        Some((
            next_clip.id.clone(),
            convert_file_src(next_path),
            next_clip.source_start_ticks as f64 / ticks_per_second,
            next_clip.duration_ticks as f64 / ticks_per_second,
            format!(
                "clip-path: inset({:.2}% {:.2}% {:.2}% {:.2}%); opacity: {:.3}; transform-origin: 50% 50%; transform: translate({:.2}%, {:.2}%) scale({:.3});",
                next_visual.crop_top as f64 / 100.0,
                next_visual.crop_right as f64 / 100.0,
                next_visual.crop_bottom as f64 / 100.0,
                next_visual.crop_left as f64 / 100.0,
                next_visual.opacity_milli as f64 / 1_000.0,
                next_visual.position_x_milli as f64 / 10.0,
                next_visual.position_y_milli as f64 / 10.0,
                next_visual.scale_milli as f64 / 1_000.0,
            ),
        ))
    });
    let current_video = EditorPreviewVideo {
        clip_id: clip.id.clone(),
        source: source.clone(),
        timeline_start: clip_timeline_start,
        timeline_end: clip_timeline_end,
        source_start: clip_source_start,
        duration: clip_timeline_end - clip_timeline_start,
        project_duration,
        style: media_style.clone(),
        position_x_percent: visual.position_x_milli as f64 / 10.0,
        position_y_percent: visual.position_y_milli as f64 / 10.0,
        scale: visual.scale_milli as f64 / 1_000.0,
        active: true,
        has_next: has_next_visual_clip,
    };
    let next_video = next_video_preview.map(|(clip_id, source, source_start, duration, style)| {
        let next_visual = next_visual_clip.map(|clip| clip.visual).unwrap_or_default();
        EditorPreviewVideo {
            clip_id,
            source,
            timeline_start: clip_timeline_end,
            timeline_end: clip_timeline_end + duration,
            source_start,
            duration,
            project_duration,
            style,
            position_x_percent: next_visual.position_x_milli as f64 / 10.0,
            position_y_percent: next_visual.position_y_milli as f64 / 10.0,
            scale: next_visual.scale_milli as f64 / 1_000.0,
            active: false,
            has_next: false,
        }
    });
    let (slot_a, slot_b) = if active_video_slot() {
        (Some(current_video), next_video)
    } else {
        (next_video, Some(current_video))
    };
    let camera_preview = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Camera)
        .and_then(|track| {
            track
                .clips
                .iter()
                .find(|camera_clip| {
                    timeline_ticks >= camera_clip.timeline_start_ticks
                        && timeline_ticks
                            < camera_clip
                                .timeline_start_ticks
                                .saturating_add(camera_clip.duration_ticks)
                })
                .or_else(|| track.clips.last())
        })
        .and_then(|camera_clip| {
            let camera_asset = project.assets.iter().find(|asset| {
                asset.id == camera_clip.asset_id && asset.kind == AssetKind::Video
            })?;
            let camera_path = asset_paths
                .iter()
                .find(|location| location.asset_id == camera_asset.id)
                .map(|location| location.path.as_str())?;
            let visual = camera_clip.visual;
            let mask_class = match visual.mask {
                VisualMask::None => "",
                VisualMask::Circle => " editor-preview-camera-circle",
            };
            let (composition_class, composition_style) = visual
                .composition
                .map(|rect| {
                    (
                        " editor-preview-camera-composed",
                        format!(
                            "--camera-x: {:.3}%; --camera-y: {:.3}%; --camera-width: {:.3}%; --camera-height: {:.3}%;",
                            rect.x_milli as f64 / 10.0,
                            rect.y_milli as f64 / 10.0,
                            rect.width_milli as f64 / 10.0,
                            rect.height_milli as f64 / 10.0,
                        ),
                    )
                })
                .unwrap_or(("", String::new()));
            Some((
                convert_file_src(camera_path),
                camera_clip.timeline_start_ticks as f64 / ticks_per_second,
                camera_clip
                    .timeline_start_ticks
                    .saturating_add(camera_clip.duration_ticks) as f64
                    / ticks_per_second,
                camera_clip.source_start_ticks as f64 / ticks_per_second,
                format!(
                    "{composition_style} clip-path: inset({:.2}% {:.2}% {:.2}% {:.2}%); opacity: {:.3}; transform: translate({:.2}%, {:.2}%) scale({:.3});",
                    visual.crop_top as f64 / 100.0,
                    visual.crop_right as f64 / 100.0,
                    visual.crop_bottom as f64 / 100.0,
                    visual.crop_left as f64 / 100.0,
                    visual.opacity_milli as f64 / 1_000.0,
                    visual.position_x_milli as f64 / 10.0,
                    visual.position_y_milli as f64 / 10.0,
                    visual.scale_milli as f64 / 1_000.0,
                ),
                format!("{mask_class}{composition_class}"),
            ))
        });
    let annotation_preview = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Annotations && !track.muted)
        .and_then(|track| {
            let annotation_clip = track.clips.iter().find(|clip| {
                timeline_ticks >= clip.timeline_start_ticks
                    && timeline_ticks
                        < clip
                            .timeline_start_ticks
                            .saturating_add(clip.duration_ticks)
            })?;
            let asset = project.assets.iter().find(|asset| {
                asset.id == annotation_clip.asset_id && asset.kind == AssetKind::Annotations
            })?;
            let path = asset_paths
                .iter()
                .find(|path| path.asset_id == asset.id)?
                .path
                .as_str();
            Some((
                asset.id.clone(),
                convert_file_src(path),
                annotation_clip.timeline_start_ticks,
                annotation_clip
                    .timeline_start_ticks
                    .saturating_add(annotation_clip.duration_ticks),
                annotation_clip.source_start_ticks,
            ))
        });
    let mut audio_previews = Vec::new();
    for track in &project.tracks {
        if !matches!(track.kind, TrackKind::Microphone | TrackKind::SystemAudio) {
            continue;
        }
        for audio_clip in &track.clips {
            let Some(audio_asset) = project
                .assets
                .iter()
                .find(|asset| asset.id == audio_clip.asset_id && asset.kind == AssetKind::Audio)
            else {
                continue;
            };
            let Some(audio_path) = asset_paths
                .iter()
                .find(|location| location.asset_id == audio_asset.id)
                .map(|location| location.path.as_str())
            else {
                continue;
            };
            audio_previews.push(EditorPreviewAudio {
                key: audio_clip.id.clone(),
                source: convert_file_src(audio_path),
                timeline_start: audio_clip.timeline_start_ticks as f64 / ticks_per_second,
                timeline_end: audio_clip
                    .timeline_start_ticks
                    .saturating_add(audio_clip.duration_ticks) as f64
                    / ticks_per_second,
                source_start: audio_clip.source_start_ticks as f64 / ticks_per_second,
                volume: f64::from(audio_clip.audio.gain_milli) / 1_000.0,
                muted: track.muted || audio_clip.audio.muted,
            });
        }
    }

    rsx! {
        section {
            class: "editor-preview",
            style: "--editor-preview-aspect: {preview_aspect_ratio()};",
            div { class: "editor-preview-stage",
                if asset.kind == AssetKind::Image {
                    img {
                        class: "editor-preview-media",
                        src: "{source}",
                        style: "{media_style}",
                        alt: "Selected visual clip"
                    }
                } else {
                    EditorVideoSlot {
                        slot_id: "editor-video-slot-a",
                        video: slot_a,
                        playing,
                        playhead_seconds,
                        active_video_slot,
                        preview_aspect_ratio,
                    }
                    EditorVideoSlot {
                        slot_id: "editor-video-slot-b",
                        video: slot_b,
                        playing,
                        playhead_seconds,
                        active_video_slot,
                        preview_aspect_ratio,
                    }
                    if let Some((camera_source, camera_timeline_start, camera_timeline_end, camera_source_start, camera_style, camera_mask_class)) = camera_preview {
                        div { class: "editor-preview-camera-layer",
                            video {
                                key: "{camera_source}",
                                id: "editor-preview-camera",
                                class: "editor-preview-camera{camera_mask_class}",
                                src: "{camera_source}",
                                style: "{camera_style}",
                                preload: "auto",
                                muted: true,
                                "data-timeline-start": "{camera_timeline_start}",
                                "data-timeline-end": "{camera_timeline_end}",
                                "data-source-start": "{camera_source_start}",
                                "data-playback-enabled": if playing() { "true" } else { "false" },
                                onloadedmetadata: move |_| {
                                    if let Some(camera) = editor_preview_camera() {
                                        let timeline = playhead_seconds()
                                            .clamp(camera_timeline_start, camera_timeline_end);
                                        camera.set_current_time(
                                            camera_source_start + timeline - camera_timeline_start,
                                        );
                                        if playing() {
                                            let _ = camera.play();
                                        }
                                        position_editor_camera_overlay();
                                    }
                                }
                            }
                        }
                    }
                    if let Some((annotation_id, annotation_source, annotation_start, annotation_end, annotation_source_start)) = annotation_preview {
                        super::editor_annotations::EditorAnnotations {
                            key: "{annotation_id}",
                            source: annotation_source,
                            timeline_start_ticks: annotation_start,
                            timeline_end_ticks: annotation_end,
                            source_start_ticks: annotation_source_start,
                            ticks_per_second: project.timebase.ticks_per_second,
                            playing,
                            playhead_seconds,
                            visual_style: annotation_style.clone()
                        }
                    }
                    if project.pointer_overlay {
                        div { class: "editor-pointer-layer", aria_hidden: "true",
                            img {
                                id: "editor-pointer-cursor",
                                class: "editor-pointer-cursor",
                                src: POINTER_ARROW_ASSET,
                                alt: ""
                            }
                            for index in 0..4 {
                                div {
                                    id: "editor-click-ripple-{index}",
                                    class: "editor-click-ripple"
                                }
                            }
                        }
                    }
                }
                canvas {
                    id: "editor-preview-freeze-frame",
                    class: "editor-preview-freeze-frame",
                    width: "1",
                    height: "1",
                    style: "{media_style}",
                    aria_hidden: "true"
                }
            }
            for audio in audio_previews {
                audio {
                    key: "{audio.key}",
                    class: "editor-preview-audio",
                    src: "{audio.source}",
                    preload: "auto",
                    "data-timeline-start": "{audio.timeline_start}",
                    "data-timeline-end": "{audio.timeline_end}",
                    "data-source-start": "{audio.source_start}",
                    "data-volume": "{audio.volume}",
                    "data-muted": if audio.muted { "true" } else { "false" },
                    "data-active": "false"
                }
            }
        }
    }
}
