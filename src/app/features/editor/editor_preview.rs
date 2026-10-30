use super::*;

#[path = "preview/element_drag.rs"]
mod element_drag;
#[path = "preview/fullscreen.rs"]
mod fullscreen;
#[path = "preview/overlays.rs"]
mod overlays;
#[path = "preview/playback_clock.rs"]
mod playback_clock;
#[path = "preview/secondary_media.rs"]
mod secondary_media;
#[path = "preview/seek_sync.rs"]
mod seek_sync;
#[path = "preview/video_presentation.rs"]
mod video_presentation;

use self::overlays::{media_overlays, render_preview_overlays};
use element_drag::*;
use fullscreen::{PreviewFullscreenControls, toggle_editor_preview_fullscreen};
use playback_clock::{TimelineMetadata, use_native_preview, use_preview_clock};
use secondary_media::{annotation_preview, audio_previews, camera_preview};
use seek_sync::use_preview_seek;
use video_presentation::{VideoPresentation, video_presentation};

#[cfg(test)]
mod element_drag_tests {
    use super::*;

    #[test]
    fn blur_strength_uses_preview_container_width_not_an_optional_layout_variable() {
        let visual=VisualAdjustment {scale_milli:300,
            region_blur:Some(kelios_project::RegionBlur {height_milli:200,strength_percent:60}),
            ..Default::default()};
        let style=preview_overlay_style(visual,true,100,200,100);
        assert!(style.contains("visibility:visible"));
        assert!(style.contains("--region-blur-sigma:calc(1cqw * 1.200000)"));
        assert!(!style.contains("--preview-content-width"));
        assert!(preview_overlay_style(visual,true,100,200,300).contains("visibility:hidden"));
    }

    #[test]
    fn resize_is_proportional_to_visible_element_and_not_capped_at_300_percent() {
        assert_eq!(resized_element_scale(350,100.0,40.0,50.0,20.0),700);
        assert_eq!(resized_element_scale(3000,100.0,40.0,50.0,20.0),6000);
        assert_eq!(resized_element_scale(350,100.0,40.0,-1000.0,-1000.0),1);
    }

    #[test]
    fn text_animation_advances_and_hides_at_clip_end() {
        let mut visual = VisualAdjustment::default();
        visual.entrance_animation = ElementAnimation::Fade;
        visual.animation_duration_ticks = 100;
        let initial = preview_overlay_style(visual, true, 200, 500, 200);
        let middle = preview_overlay_style(visual, true, 200, 500, 250);
        let visible = preview_overlay_style(visual, true, 200, 500, 400);
        assert!(initial.contains("opacity: 0.000"));
        assert!(middle.contains("opacity: 0.500"));
        assert!(visible.contains("opacity: 1.000"));
        assert!(preview_overlay_style(visual, true, 200, 500, 700).contains("visibility: hidden"));
        assert!(!preview_overlay_active(200, 500, 199));
        assert!(preview_overlay_active(200, 500, 200));
        assert!(!preview_overlay_active(200, 500, 700));
    }

    #[test]
    fn released_drag_ignores_hover_and_duplicate_finish_events() {
        let mut drag = PreviewElementDrag {
            clip_id: "text-clip".into(), pointer_id: 1,
            pointer_start_x: 0.0, pointer_start_y: 0.0,
            kind: PreviewElementDragKind::Move,
            original: VisualAdjustment::default(), current: VisualAdjustment::default(),
            clip_duration: 1_000_000, initial_width: 100.0, initial_height: 40.0, committing: false,
        };
        assert!(drag.accepts_pointer("text-clip", 1));
        assert!(!drag.accepts_pointer("another-clip", 1));
        assert!(!drag.accepts_pointer("text-clip", 2));
        drag.committing = true;
        assert!(!drag.accepts_pointer("text-clip", 1));
    }

    fn background_preview_fixture()->Element {
        let mut project=ProjectManifest::new("background-preview",2.0,30);
        project.add_recording_track(TrackKind::Screen,"screen.mp4");
        for (id,kind,is_element) in [("voice",AssetKind::Audio,false),("shape",AssetKind::Image,true)] {
            project.assets.push(kelios_project::ProjectAsset {id:id.into(),kind,display_name:None,is_element,generated:false,relative_path:format!("{id}.bin"),duration_ticks:2_000_000,waveform:None});
            project.apply_edit(EditOperation::AddAssetToTimeline {asset_id:id.into(),timeline_start_ticks:0,as_element:is_element}).unwrap();
        }
        project.apply_edit(EditOperation::DeleteClip {clip_id:"clip-screen".into()}).unwrap();
        project.output_canvas.background_rgb=0x2040c0;
        let paths=["voice","shape"].into_iter().map(|id|EditorAssetPath {asset_id:id.into(),path:format!("data:image/png;base64,{id}"),thumbnail_path:None}).collect();
        let session=use_signal(||None::<EditorSessionInfo>);
        let error=use_signal(String::new);
        let playing=use_signal(||false);
        let playhead_seconds=use_signal(||0.0);
        rsx! {EditorPreview {video_adjustments:Default::default(),error,session,project,selected_clip:String::new(),asset_paths:paths,playing,playhead_seconds,
            on_clear_selection:move |_|{},on_select_clip:move |_|{},on_edit_element:move |_|{},on_edit:move |_|{}}}
    }

    #[test]
    fn background_preview_keeps_overlays_and_audio_mounted_without_promoting_an_element() {
        use dioxus::dioxus_core::{Mutation,VirtualDom};
        let mut dom=VirtualDom::new(background_preview_fixture);
        let mutations=dom.rebuild_to_vec();
        assert!(mutations.edits.iter().any(|edit|matches!(edit,Mutation::NewEventListener {name,..} if name=="contextmenu")),"The shape must still have its normal editing interaction");
        let debug=format!("{:?}",mutations.edits);
        assert!(debug.contains("data:image/png;base64,voice"),"Independent audio must remain mounted");
        assert!(debug.contains("data:image/png;base64,shape"),"The element must remain mounted");
        assert!(debug.contains("background-color:#2040C0"),"The selected canvas color must fill the empty content region");
        assert!(!debug.contains("editor-video-slot-a"),"An element must never become the main-video clock");
        assert!(!debug.contains("Kelios mark with fixed export colors"),"Preview must not mount export branding");
    }

    #[test]
    fn preview_does_not_need_an_activation_context() {
        let mut dom=dioxus::dioxus_core::VirtualDom::new(background_preview_fixture);
        let debug=format!("{:?}",dom.rebuild_to_vec().edits);
        assert!(!debug.contains("Kelios mark with fixed export colors"));
    }
}

#[component]
pub(super) fn EditorPreview(
    video_adjustments: kelios_project::VideoAdjustments,
    error: Signal<String>,
    session: Signal<Option<EditorSessionInfo>>,
    project: ProjectManifest,
    selected_clip: String,
    asset_paths: Vec<EditorAssetPath>,
    playing: Signal<bool>,
    playhead_seconds: Signal<f64>,
    on_clear_selection: EventHandler<()>,
    on_select_clip: EventHandler<String>,
    on_edit_element: EventHandler<String>,
    on_edit: EventHandler<EditOperation>,
    #[props(default = false)] read_only: bool,
) -> Element {
    let playing = playing;
    let has_transitions = project
        .tracks
        .iter()
        .any(|track| track.clips.iter().any(|clip| clip.transition_out.is_some()));
    let has_filters = !video_adjustments.neutral() || !project.clip_video_adjustments.is_empty();
    let reels=project.output_canvas.reels_enabled();
    let effective_canvas=project.output_canvas.effective();
    let has_ambient = !reels &&
        project.output_canvas.ambient.mode != kelios_project::CanvasBackgroundMode::Color;
    let needs_web_preview=has_ambient || effective_canvas.framing.fit==kelios_project::CanvasFit::Fill;
    use_native_preview(
        session,
        read_only,
        has_transitions,
        has_filters,
        needs_web_preview,
    );
    let playhead_seconds = playhead_seconds;
    let pause_json=use_memo(move ||session.read().as_ref().map(|active|serde_json::to_string(&active.project.pause_map()).unwrap_or_default()).unwrap_or_default());
    let preview_fullscreen = use_signal(|| false);
    use_drop(editor_audio_playback::clear_editor_audio_routes);
    let mut element_drag = use_signal(|| None::<PreviewElementDrag>);
    use_effect(move || {
        if !editor_commands::editor_edits_pending()
            && element_drag.peek().as_ref().is_some_and(|d| d.committing)
        {
            element_drag.set(None);
        }
    });
    let active_video_slot = use_signal(|| true);
    let preview_aspect_ratio = use_signal(|| 16.0 / 9.0);
    let timeline_metadata = use_preview_clock(
        session,
        playing,
        playhead_seconds,
        active_video_slot,
        element_drag,
        read_only,
    );
    let _ = selected_clip;
    let ticks_per_second = f64::from(project.timebase.ticks_per_second.max(1));
    let timeline_seconds = playhead_seconds().clamp(0.0, project.duration_seconds());
    let timeline_ticks = (timeline_seconds * ticks_per_second).round() as u64;
    let visual_track = project.tracks.iter().find(|track| {
        track.kind == TrackKind::Screen
            && track.clips.iter().any(|clip| {
                project.assets.iter().any(|asset| {
                    asset.id == clip.asset_id
                        && matches!(asset.kind, AssetKind::Video | AssetKind::Image)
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
                        .saturating_add(clip.transition_out.filter(|effect|effect.inserted).map_or(0,|effect|effect.duration_ticks))
        })
        .or_else(|| {
            (visual_clips.last().is_some_and(|clip| {
                timeline_ticks == project.duration_ticks
                    && clip.timeline_start_ticks.saturating_add(clip.duration_ticks) == project.duration_ticks
            }))
            .then(|| visual_clips.last().copied())
            .flatten()
        });
    let background_only = preview_clip.is_none();
    use_preview_seek(
        &project,
        &asset_paths,
        preview_clip,
        timeline_ticks,
        session,
        playing,
        playhead_seconds,
        timeline_metadata,
    );
    let next_visual_clip = preview_clip.and_then(|clip| {
        visual_clips
            .iter()
            .position(|candidate| candidate.id == clip.id)
            .and_then(|index| visual_clips.get(index + 1))
            .copied()
    });
    let asset = preview_clip.and_then(|clip| {
        project
            .assets
            .iter()
            .find(|asset| asset.id == clip.asset_id)
    });
    if preview_clip.is_some() && asset.is_none() {
        return rsx! {
            section { class: "editor-preview editor-preview-empty",
                p { "The selected media is unavailable." }
            }
        };
    };
    let path = asset.and_then(|asset| {
        asset_paths
            .iter()
            .find(|location| location.asset_id == asset.id)
            .map(|location| location.path.as_str())
    });
    if asset.is_some() && path.is_none() {
        return rsx! {
            section { class: "editor-preview editor-preview-empty",
                p { "The selected media path is unavailable." }
            }
        };
    };
    let project_duration = project.duration_seconds();
    let replay_video_id = visual_clips
        .iter()
        .find(|clip| {
            clip.timeline_start_ticks == 0
                && project
                    .assets
                    .iter()
                    .any(|asset| asset.id == clip.asset_id && asset.kind == AssetKind::Video)
        })
        .map(|clip| clip.id.clone())
        .unwrap_or_default();
    let replay_image_id = visual_clips
        .iter()
        .find(|clip| {
            clip.timeline_start_ticks == 0
                && project
                    .assets
                    .iter()
                    .any(|asset| asset.id == clip.asset_id && asset.kind == AssetKind::Image)
        })
        .map(|clip| clip.id.clone())
        .unwrap_or_default();
    let preview_owner = session
        .read()
        .as_ref()
        .map(|active| {
            format!(
                "{}:{}",
                active.output_path,
                active.native_session_id().unwrap_or_default()
            )
        })
        .unwrap_or_else(|| project.project_id.clone());
    let VideoPresentation {
        source,
        preview_filter_active,
        annotation_style,
        media_style,
        slot_a,
        slot_b,
    } = video_presentation(
        &project,
        &asset_paths,
        preview_clip,
        next_visual_clip,
        path,
        video_adjustments,
        timeline_ticks,
        timeline_metadata,
        active_video_slot,
    );
    let camera_preview = camera_preview(
        &project,
        &asset_paths,
        timeline_ticks,
        session,
        preview_aspect_ratio,
    );
    let reels_camera=if reels {camera_preview.clone()}else{None};
    let reels_camera_active=reels_camera.is_some();
    let reels_layout=project.output_canvas.reels;
    let reels_camera_opacity=project.reels_camera_at(timeline_ticks).map_or(1000,|clip|clip.visual.opacity_milli);
    let active_element_drag = element_drag.read().clone();
    if let Some(committed) = active_element_drag
        .as_ref()
        .filter(|drag| drag.committing)
        .filter(|drag| {
            project
                .tracks
                .iter()
                .flat_map(|track| track.clips.iter())
                .find(|clip| clip.id == drag.clip_id)
                .is_some_and(|clip| clip.visual == drag.current)
        })
        .cloned()
    {
        spawn(async move {
            next_animation_frame().await;
            let should_clear = element_drag.read().as_ref().is_some_and(|active| {
                active.committing
                    && active.clip_id == committed.clip_id
                    && active.current == committed.current
            });
            if should_clear {
                element_drag.set(None);
            }
        });
    }
    let media_overlays = media_overlays(
        &project,
        &asset_paths,
        timeline_ticks,
        active_element_drag.as_ref(),
        &selected_clip,
        read_only,
    );
    let annotation_preview = annotation_preview(&project, &asset_paths, timeline_ticks);
    let audio_previews = audio_previews(&project, &asset_paths);

    let stable_source_aspect = session
        .read()
        .as_ref()
        .and_then(|active| active.source_aspect_ratio)
        .unwrap_or(preview_aspect_ratio());
    let canvas_aspect = match project.output_canvas.aspect {
        kelios_project::OutputAspect::Source => stable_source_aspect,
        kelios_project::OutputAspect::Wide => 16.0 / 9.0,
        kelios_project::OutputAspect::Square => 1.0,
        kelios_project::OutputAspect::Portrait => 9.0 / 16.0,
    };
    let canvas_color = format!("#{:06X}", project.output_canvas.background_rgb);
    let canvas_padding = effective_canvas.padding_percent;
    let framing=effective_canvas.framing;
    use_effect(use_reactive!(|(framing,reels_layout,reels_camera_active)| {
        let _=(framing,reels_layout,reels_camera_active);
        position_editor_camera_overlay();
    }));
    let pattern_source = project.canvas_pattern.as_ref().and_then(|pattern|
        asset_paths.iter().find(|path|path.asset_id==pattern.asset_id).map(|path|editor_asset_source(&path.path)));

    rsx! {
        section {
            id: "editor-video-preview",
            "data-project-duration": "{project_duration}",
            "data-pause-map": pause_json(),
            "data-has-timeline-pauses": (!project.timeline_pauses.is_empty()).to_string(),
            "data-project-owner":"{preview_owner}",
            "data-replay-video-id":"{replay_video_id}",
            "data-replay-image-id":"{replay_image_id}",
            "data-effect-time":"{timeline_seconds}",
            "data-effect-playing":playing().to_string(),
            class: if preview_fullscreen() { "editor-preview fullscreen" } else { "editor-preview" },
            style: "--editor-preview-aspect: {canvas_aspect};",
            tabindex: "-1",
            onkeydown: move |event| {
                if event.key() == Key::Escape && preview_fullscreen() {
                    toggle_editor_preview_fullscreen(preview_fullscreen);
                }
            },
            div {
                id: "editor-preview-stage",
                class: "editor-preview-stage",
                onclick: move |_| on_clear_selection.call(()),
                div {
                    id: "editor-preview-canvas",
                    class: "editor-preview-canvas",
                    style: "background-color: {canvas_color};",
                    "data-canvas-aspect": "{canvas_aspect}",
                    "data-source-aspect": "{stable_source_aspect}",
                    "data-canvas-padding": "{canvas_padding}",
                    "data-reels-layout":if reels {if reels_layout==kelios_project::ReelsLayout::CameraTop {"top"}else{"bottom"}}else{"standard"},
                    "data-reels-camera-active":reels_camera_active.to_string(),
                    "data-canvas-fit":if framing.fit==kelios_project::CanvasFit::Fill {"fill"}else{"fit"},
                    "data-canvas-position-x":"{framing.x_percent}",
                    "data-canvas-position-y":"{framing.y_percent}",
                    "data-canvas-ambient":if needs_web_preview {"video"}else{"color"},
                    "data-canvas-background":if has_ambient {"video"}else{"color"},
                    canvas_background::AmbientPreview {settings:effective_canvas.ambient,error}
                    canvas_follow::FollowPreview {project:project.clone(),owner:preview_owner.clone()}
                    canvas_background::PatternPreview {settings:project.canvas_pattern.clone(),source:pattern_source,
                        color:project.output_canvas.background_rgb,
                        enabled:!reels&&project.output_canvas.ambient.mode==kelios_project::CanvasBackgroundMode::ImagePattern,error}
                    if let Some((source,start,end,source_start,source_duration,_,_))=reels_camera {
                        canvas_reels::ReelsCamera {source,start,end,source_start,source_duration,
                            top:reels_layout==kelios_project::ReelsLayout::CameraTop,opacity:reels_camera_opacity,playing,playhead_seconds}
                    }
                    div {id:"editor-preview-viewport",class:"editor-preview-viewport",
                    "data-canvas-ambient":if needs_web_preview {"video"}else{"color"},
                    div {
                        id: "editor-preview-content",
                        class: if preview_filter_active {"editor-preview-content editor-filter-preview-requested"}else{"editor-preview-content"},
                        style:if background_only {format!("background-color:{};",if has_ambient {"#000000"}else{&canvas_color})}else{String::new()},
                if visual_clips.last().is_some_and(|clip|clip.timeline_start_ticks.saturating_add(clip.duration_ticks) < project.duration_ticks) {
                    div { id:"editor-preview-audio-tail", class:"editor-preview-audio-tail",
                        "data-video-end":visual_clips.last().map(|clip|clip.timeline_start_ticks.saturating_add(clip.duration_ticks) as f64 / ticks_per_second).unwrap_or(project_duration),
                        style:if visual_clips.last().is_some_and(|clip|timeline_ticks >= clip.timeline_start_ticks.saturating_add(clip.duration_ticks)) {"display:block"}else{"display:none"},
                        aria_hidden:"true",
                    }
                }
                if asset.is_some_and(|asset|asset.kind == AssetKind::Image) {
                    img {
                        class: "editor-preview-media",
                        crossorigin: "anonymous",
                        src: "{source}",
                        style: "{media_style}",
                        alt: "Selected visual clip",
                        "data-clip-id":preview_clip.map(|clip|clip.id.clone()).unwrap_or_default(),
                        onload: move |_| position_editor_camera_overlay(),
                    }
                } else if preview_clip.is_some() {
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
                }
                div { class: "editor-preview-overlays",
                    {render_preview_overlays(&project,media_overlays,element_drag,playhead_seconds,playing,read_only,on_select_clip,on_edit_element,on_edit)}
                    if let Some((camera_source, camera_timeline_start, camera_timeline_end, camera_source_start, camera_source_duration, camera_style, camera_mask_class)) = camera_preview.filter(|_|!reels) {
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
                                "data-source-duration": "{camera_source_duration}",
                                "data-duration": "{camera_timeline_end - camera_timeline_start}",
                                "data-playback-enabled": if playing() { "true" } else { "false" },
                                onloadedmetadata: move |_| {
                                    if let Some(camera) = editor_preview_camera() {
                                        let timeline = playhead_seconds()
                                            .clamp(camera_timeline_start, camera_timeline_end);
                                        camera.set_current_time(
                                            camera_source_start + (timeline - camera_timeline_start)
                                                * camera_source_duration / (camera_timeline_end - camera_timeline_start).max(0.000_001),
                                        );
                                        if playing()&&!editor_replay_pending()&&!editor_timeline_holding() {
                                            let _ = camera.play();
                                        }
                                        position_editor_camera_overlay();
                                    }
                                }
                            }
                        }
                    }
                    if let Some((annotation_id, annotation_source, annotation_start, annotation_end, annotation_source_start, annotation_source_duration)) = annotation_preview {
                        super::editor_annotations::EditorAnnotations {
                            error,
                            key: "{annotation_id}",
                            source: annotation_source,
                            override_document: project.drawing_document(&annotation_id).cloned(),
                            timeline_start_ticks: annotation_start,
                            timeline_end_ticks: annotation_end,
                            source_start_ticks: annotation_source_start,
                            source_duration_ticks: annotation_source_duration,
                            ticks_per_second: project.timebase.ticks_per_second,
                            playing,
                            playhead_seconds,
                            visual_style: annotation_style.clone()
                        }
                    }
                    editor_video_adjustments::VideoAdjustmentPreview { adjustments: video_adjustments, clip_filters:project.clip_video_adjustments.clone(), error }
                    editor_transitions::TransitionPreview {project:project.clone(),asset_paths:asset_paths.clone(),error}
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
                    }
                div {
                    id: "editor-preview-caption",
                    class: match project.caption_style {
                        kelios_project::CaptionStyle::Box => "editor-preview-caption style-box",
                        kelios_project::CaptionStyle::Outline => "editor-preview-caption style-outline",
                        kelios_project::CaptionStyle::Minimal => "editor-preview-caption style-minimal",
                    },
                    aria_hidden: "true"
                }
                if !project.has_timeline_content() {
                    div {class:"editor-preview-empty-prompt",role:"status",
                        p {"Your timeline is empty"}
                        span {if project.assets.is_empty() {"Import a video, image or audio to get started."}else{"Add media or audio, or Undo your last deletion."}}
                    }
                }
                if !preview_fullscreen() {
                    button {
                        class: "editor-preview-fullscreen-toggle",
                        title: "Fullscreen preview",
                        aria_label: "Open fullscreen preview",
                        aria_pressed: "false",
                        onclick: move |event| {
                            event.stop_propagation();
                            toggle_editor_preview_fullscreen(preview_fullscreen);
                        },
                        Maximize2 { size: 19, stroke_width: 2 }
                    }
                }
                }
            }
            if preview_fullscreen() {
                PreviewFullscreenControls {preview_fullscreen,timeline_seconds,project_duration,has_timeline_content:project.has_timeline_content(),playhead_seconds,playing}

            }
            for audio in audio_previews {
                audio {
                    key: "{audio.key}",
                    class: "editor-preview-audio",
                    crossorigin: "anonymous",
                    src: "{audio.source}",
                    preload: "auto",
                    "data-timeline-start": "{audio.timeline_start}",
                    "data-timeline-end": "{audio.timeline_end}",
                    "data-source-start": "{audio.source_start}",
                    "data-source-duration": "{audio.source_duration}",
                    "data-duration": "{audio.timeline_end - audio.timeline_start}",
                    "data-volume": "{audio.volume}",
                    "data-muted": if audio.muted { "true" } else { "false" },
                    "data-fade-in": "{audio.fade_in}",
                    "data-fade-out": "{audio.fade_out}",
                    "data-active": "false"
                }
            }
        }
    }
}
