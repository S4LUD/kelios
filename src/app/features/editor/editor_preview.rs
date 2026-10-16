use super::*;

#[derive(Clone, Copy, PartialEq)]
enum PreviewElementDragKind {
    Move,
    Resize,
}

#[derive(Clone, PartialEq)]
struct PreviewElementDrag {
    clip_id: String,
    pointer_id: i32,
    pointer_start_x: f64,
    pointer_start_y: f64,
    kind: PreviewElementDragKind,
    original: VisualAdjustment,
    current: VisualAdjustment,
    clip_duration: u64,
    initial_width: f64,
    initial_height: f64,
    committing: bool,
}

impl PreviewElementDrag {
    fn accepts_pointer(&self, clip_id: &str, pointer_id: i32) -> bool {
        !self.committing && self.clip_id == clip_id && self.pointer_id == pointer_id
    }
}

#[cfg(test)]
mod element_drag_tests {
    use super::*;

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
        let pro=try_consume_context::<bool>().unwrap_or(false);
        let access=use_signal(move ||crate::app::pro_features::FeatureAccess {high_export:pro,..Default::default()});
        let prompt=use_signal(||None::<String>);
        use_context_provider(||crate::app::pro_features::ProUi {access,prompt});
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
        assert!(debug.contains("Kelios mark with fixed export colors"),"Free preview must mount the shared branding artwork");
    }

    #[test]
    fn pro_preview_does_not_mount_free_export_branding() {
        let mut dom=dioxus::dioxus_core::VirtualDom::new(background_preview_fixture);
        dom.provide_root_context(true);
        let debug=format!("{:?}",dom.rebuild_to_vec().edits);
        assert!(!debug.contains("Kelios mark with fixed export colors"));
    }
}

fn preview_element_id(clip_id: &str) -> String {
    let safe = clip_id
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    format!("editor-preview-element-{safe}")
}

fn preview_overlay_active(start: u64, duration: u64, ticks: u64) -> bool {
    ticks >= start && ticks < start.saturating_add(duration)
}

fn preview_overlay_style(visual: VisualAdjustment, is_element: bool, start: u64, duration: u64, ticks: u64) -> String {
    if !is_element && let Some(rect)=visual.composition {
        let size=if visual.mask==kelios_project::VisualMask::Circle {
            let side=format!("min(calc(var(--preview-content-width,0px)*{:.6}),calc(var(--preview-content-height,0px)*{:.6}))",f64::from(rect.width_milli)/1000.0,f64::from(rect.height_milli)/1000.0);
            format!("width:{side};height:{side};")
        }else{format!("width:{:.3}%;height:{:.3}%;",f64::from(rect.width_milli)/10.0,f64::from(rect.height_milli)/10.0)};
        return format!("visibility:{};left:{:.3}%;top:{:.3}%;{size}opacity:{:.3};transform:none;border-radius:{};",
            if preview_overlay_active(start,duration,ticks) {"visible"}else{"hidden"},
            f64::from(rect.x_milli)/10.0,f64::from(rect.y_milli)/10.0,
            f64::from(visual.opacity_milli)/1000.0,if visual.mask==kelios_project::VisualMask::Circle {"50%"}else{"0"});
    }
    let local = ticks.saturating_sub(start);
    let animation_duration = visual.animation_duration_ticks.max(1) as f64;
    let animation = |kind, progress: f64| match kind {
        ElementAnimation::None => (1.0, 1.0, 0.0),
        ElementAnimation::Fade => (progress, 1.0, 0.0),
        ElementAnimation::Scale => (1.0, 0.75 + 0.25 * progress, 0.0),
        ElementAnimation::SlideUp => (1.0, 1.0, (1.0 - progress) * 12.0),
    };
    let entrance = if is_element { animation(visual.entrance_animation, (local as f64 / animation_duration).clamp(0.0, 1.0)) } else { (1.0, 1.0, 0.0) };
    let exit = if is_element { animation(visual.exit_animation, (duration.saturating_sub(local) as f64 / animation_duration).clamp(0.0, 1.0)) } else { (1.0, 1.0, 0.0) };
    format!("visibility: {}; left: {:.3}%; top: {:.3}%; width: {:.3}%; opacity: {:.3}; transform: translate(-50%, -50%) scale({:.3}) rotate({:.3}deg);",
        if preview_overlay_active(start, duration, ticks) { "visible" } else { "hidden" },
        50.0 + visual.position_x_milli as f64 / 10.0,
        50.0 + visual.position_y_milli as f64 / 10.0 + entrance.2 + exit.2,
        visual.scale_milli as f64 / 10.0,
        visual.opacity_milli as f64 / 1_000.0 * entrance.0 * exit.0,
        entrance.1 * exit.1, visual.rotation_milli_degrees as f64 / 1000.0)
}

/// Drive mounted overlays from the same clock as video, without rerendering
/// the editor for every animation frame. Only membership changes need a render.
fn sync_preview_element_overlays(project: &ProjectManifest, ticks: u64, drag: Option<&PreviewElementDrag>, live:bool) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else { return; };
    for track in project.tracks.iter().filter(|track| matches!(track.kind, TrackKind::Media | TrackKind::Stickers) && !track.muted) {
        for clip in &track.clips {
            let Some(element) = document.get_element_by_id(&preview_element_id(&clip.id)) else { continue; };
            let visual=drag.filter(|drag| drag.clip_id == clip.id).map(|drag| drag.current).unwrap_or(clip.visual);
            let visual=if live {element_editor::preview_visual(&clip.id,visual)}else{visual};
            let _ = element.set_attribute("style", &preview_overlay_style(visual, track.kind == TrackKind::Stickers, clip.timeline_start_ticks, clip.duration_ticks, ticks));
        }
    }
}

fn begin_preview_element_drag(
    mut drag: Signal<Option<PreviewElementDrag>>,
    clip_id: String,
    pointer_id: i32,
    pointer_x: f64,
    pointer_y: f64,
    kind: PreviewElementDragKind,
    visual: VisualAdjustment,
    clip_duration: u64,
) {
    let mut initial_width = 1.0;
    let mut initial_height = 1.0;
    if let Some(element) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id(&preview_element_id(&clip_id)))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        if let Ok(Some(hit)) = element.query_selector(".editor-preview-element-hit") {
            if let Ok(hit) = hit.dyn_into::<web_sys::HtmlElement>() {
                initial_width = f64::from(hit.offset_width()).max(1.0);
                initial_height = f64::from(hit.offset_height()).max(1.0);
            }
        }
        let _ = element.set_pointer_capture(pointer_id);
    }
    element_editor::set_visual_preview(&clip_id,visual,false);
    drag.set(Some(PreviewElementDrag {
        clip_id,
        pointer_id,
        pointer_start_x: pointer_x,
        pointer_start_y: pointer_y,
        kind,
        original: visual,
        current: visual,
        clip_duration,
        initial_width,
        initial_height,
        committing: false,
    }));
}

fn update_preview_element_drag(
    mut drag: Signal<Option<PreviewElementDrag>>,
    clip_id: &str,
    pointer_id: i32,
    pointer_x: f64,
    pointer_y: f64,
) {
    let Some(mut current) = drag.read().clone() else {
        return;
    };
    if !current.accepts_pointer(clip_id, pointer_id) {
        return;
    }
    let Some(stage) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("editor-preview-content"))
    else {
        return;
    };
    let bounds = stage.get_bounding_client_rect();
    if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return;
    }
    let delta_x = pointer_x - current.pointer_start_x;
    let delta_y = pointer_y - current.pointer_start_y;
    match current.kind {
        PreviewElementDragKind::Move => {
            current.current.position_x_milli = (current.original.position_x_milli
                + (delta_x * 1_000.0 / bounds.width()).round() as i32)
                .clamp(-1_000, 1_000);
            current.current.position_y_milli = (current.original.position_y_milli
                + (delta_y * 1_000.0 / bounds.height()).round() as i32)
                .clamp(-1_000, 1_000);
        }
        PreviewElementDragKind::Resize => {
            let angle = (f64::from(current.original.rotation_milli_degrees) / 1000.0).to_radians();
            let (sin, cos) = angle.sin_cos();
            current.current.scale_milli = resized_element_scale(current.original.scale_milli,
                current.initial_width, current.initial_height, cos*delta_x+sin*delta_y, -sin*delta_x+cos*delta_y);
        }
    }
    element_editor::set_visual_preview(&current.clip_id,current.current,false);
    drag.set(Some(current));
}

fn resized_element_scale(original: u16, width: f64, height: f64, dx: f64, dy: f64) -> u16 {
    let (width, height) = (width.max(1.0), height.max(1.0));
    let ratio = 1.0 + 2.0 * (width*dx + height*dy) / (width*width + height*height);
    (f64::from(original) * ratio).round().clamp(1.0, f64::from(u16::MAX)) as u16
}

fn finish_preview_element_drag(
    mut drag: Signal<Option<PreviewElementDrag>>,
    clip_id: &str,
    pointer_id: i32,
    on_edit: EventHandler<EditOperation>,
) {
    let Some(current) = drag.read().clone() else {
        return;
    };
    if !current.accepts_pointer(clip_id, pointer_id) {
        return;
    }
    // Mark the gesture finished before releasing capture: lostpointercapture
    // may run immediately and must not submit a second edit.
    let mut committed = current.clone();
    committed.committing = true;
    drag.set(Some(committed.clone()));
    if let Some(element) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id(&preview_element_id(clip_id)))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = element.release_pointer_capture(pointer_id);
    }
    if current.current == current.original {
        drag.set(None);
        element_editor::clear_visual_preview(clip_id);
        return;
    }
    let mut visual = current.current;
    visual.animation_duration_ticks = visual.animation_duration_ticks.min(current.clip_duration);
    element_editor::set_visual_preview(&current.clip_id,visual,true);
    on_edit.call(EditOperation::PatchElementVisual {
        clip_id: current.clip_id,
        patch: kelios_project::ElementVisualPatch::between(current.original, visual),
    });
}

fn toggle_editor_preview_fullscreen(mut preview_fullscreen: Signal<bool>) {
    let transition = capture_editor_layout_transition("#editor-video-preview");
    preview_fullscreen.set(!preview_fullscreen());
    animate_editor_layout_transition(transition);
    spawn(async move {
        next_animation_frame().await;
        if let Some(element) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("editor-video-preview"))
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = element.focus();
        }
    });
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
    #[props(default=false)] read_only:bool,
) -> Element {
    let playing = playing;
    let license = pro_ui();
    let has_transitions=project.tracks.iter().any(|track|track.clips.iter().any(|clip|clip.transition_out.is_some()));
    let has_filters=!video_adjustments.neutral()||!project.clip_video_adjustments.is_empty();
    let has_ambient=project.output_canvas.ambient.mode!=kelios_project::CanvasBackgroundMode::Color;
    let mut native_editor=use_signal(||None::<document::Eval>);
    use_effect(use_reactive!(|(read_only,has_transitions,has_filters,has_ambient)|{
        let revision=session.read().as_ref().and_then(|s|s.edit_revision.clone());
        let current=*native_editor.peek();
        let current=current.unwrap_or_else(||{
            let current=document::eval(include_str!("../../../../assets/native-editor-preview.js"));
            native_editor.set(Some(current));current
        });
        let _=current.send(serde_json::json!({"enabled":!read_only&&!has_transitions&&!has_filters&&!has_ambient,"revision":revision}));
    }));
    use_drop(move||{if let Some(current)=*native_editor.peek(){let _=current.send(serde_json::json!({"stop":true}));}});
    let playhead_seconds = playhead_seconds;
    let preview_fullscreen = use_signal(|| false);
    use_drop(editor_audio_playback::clear_editor_audio_routes);
    let mut element_drag = use_signal(|| None::<PreviewElementDrag>);
    use_effect(move || {
        if !editor_commands::editor_edits_pending() && element_drag.peek().as_ref().is_some_and(|d|d.committing) {element_drag.set(None);}
    });
    let active_video_slot = use_signal(|| true);
    let preview_aspect_ratio = use_signal(|| 16.0 / 9.0);
    let timeline_metadata = use_memo(move || {
        session.read().as_ref().map(|active| (
            active.project.timeline_recording_interactions(),
            active.project.timeline_auto_zoom(),
        ))
    });
    let mut playback_clock = playing;
    let mut playback_playhead = playhead_seconds;
    // Covers history, AI application and other project replacement paths,
    // not only edits dispatched through the ordinary mutation queue.
    use_effect(move || {
        let duration = session.read().as_ref().map(|active| active.project.duration_seconds()).unwrap_or_default();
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
            let mut last_viewport_width=None;
            let mut last_overlay_membership = Vec::<String>::new();
            let mut clock_timeline = playback_playhead();
            let mut observed_playhead = clock_timeline;
            loop {
                let viewport_width=web_sys::window().and_then(|w|w.inner_width().ok()).and_then(|v|v.as_f64());
                if viewport_width!=last_viewport_width {last_viewport_width=viewport_width;position_editor_assistant_panel();}
                if playback_clock() {
                    next_animation_frame().await;
                    // A speed edit or pause can stop playback while this frame
                    // is pending. Do not overwrite its restored playhead using
                    // media attributes from the previous timeline.
                    if !playback_clock() {
                        last_frame_ms = js_sys::Date::now();
                        continue;
                    }
                    if editor_replay_pending(){last_frame_ms=js_sys::Date::now();clock_timeline=playback_playhead();observed_playhead=clock_timeline;continue;}
                    let stage_size = web_sys::window()
                        .and_then(|window| window.document())
                        .and_then(|document| document.get_element_by_id("editor-preview-stage"))
                        .map(|stage| {
                            let canvas = stage
                                .query_selector("#editor-preview-canvas")
                                .ok()
                                .flatten();
                            let bounds=stage.get_bounding_client_rect();
                            (
                                bounds.width(),
                                bounds.height(),
                                canvas.as_ref().and_then(|canvas| canvas.get_attribute("data-canvas-aspect")),
                                canvas.as_ref().and_then(|canvas| canvas.get_attribute("data-source-aspect")),
                                canvas.and_then(|canvas| canvas.get_attribute("data-canvas-padding")),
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
                    if requested != observed_playhead { clock_timeline = requested; }
                    observed_playhead = requested;
                    let timeline = sync_editor_playhead_position().unwrap_or_else(|| {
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
                        if let Some(media)=editor_preview_media() { let _=media.pause(); }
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
                        let membership = project.tracks.iter()
                            .filter(|track| matches!(track.kind, TrackKind::Media | TrackKind::Stickers) && !track.muted)
                            .flat_map(|track| &track.clips)
                            .filter(|clip| preview_overlay_active(clip.timeline_start_ticks, clip.duration_ticks, timeline_ticks))
                            .map(|clip| clip.id.clone()).collect::<Vec<_>>();
                        if membership != last_overlay_membership {
                            last_overlay_membership = membership;
                            playback_playhead.set(timeline);
                        }
                        sync_preview_element_overlays(project, timeline_ticks, element_drag.peek().as_ref(),!read_only);
                        let mapped = timeline_metadata.read();
                        if let Some((interactions, plan)) = mapped
                            .as_ref()
                            .filter(|_| project.recording_source_time_at(timeline_ticks).is_some())
                        {
                            apply_editor_auto_zoom(
                                plan.as_ref(),
                                ticks_per_second,
                                timeline,
                            );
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
                            let bounds=stage.get_bounding_client_rect();
                            (
                                bounds.width(),
                                bounds.height(),
                                canvas.as_ref().and_then(|canvas| canvas.get_attribute("data-canvas-aspect")),
                                canvas.as_ref().and_then(|canvas| canvas.get_attribute("data-source-aspect")),
                                canvas.and_then(|canvas| canvas.get_attribute("data-canvas-padding")),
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
                            let active_recording = project.recording_source_time_at(timeline_ticks).is_some();
                            let mapped = timeline_metadata.read();
                            let mapped_interactions = mapped.as_ref().map(|value| value.0.as_slice()).unwrap_or(&project.interactions);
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
                            * f64::from(active.project.timebase.ticks_per_second.max(1))).round() as u64;
                        sync_preview_element_overlays(&active.project, ticks, element_drag.peek().as_ref(),!read_only);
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
            (visual_clips.last().is_some_and(|clip|timeline_ticks >= clip.timeline_start_ticks.saturating_add(clip.duration_ticks)))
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
            editor_asset_source(path),
            clip.timeline_start_ticks as f64 / ticks_per_second,
            clip.timeline_start_ticks
                .saturating_add(clip.duration_ticks) as f64
                / ticks_per_second,
            clip.source_start_ticks as f64 / ticks_per_second,
            clip.source_duration_ticks() as f64 / ticks_per_second,
        ))
    });
    let effect_pointer_overlay = project.pointer_overlay;
    let effect_baked_cursor = project.baked_cursor;
    let effect_cursor_size_percent = project.cursor_size_percent;
    let effect_ticks_per_second = project.timebase.ticks_per_second;
    let effect_recording_active = project.recording_source_time_at(timeline_ticks).is_some();
    let background_only=preview_clip.is_none();
    use_effect(move || {
        let timeline=playhead_seconds();
        let _project=session.read();
        if background_only && !playing() {
            spawn(async move {
                next_animation_frame().await;
                if playing() || playhead_seconds()!=timeline {return;}
                if let Some(active)=session.peek().as_ref() {
                    apply_editor_caption_overlay(&active.project,timeline);
                }
                seek_editor_media_to_timeline(timeline,false);
            });
        }
    });
    use_effect(move || {
        let timeline = playhead_seconds();
        let Some((clip_id, source, timeline_start, timeline_end, source_start, source_duration)) =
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
        let desired_source = *source_start
            + (timeline.clamp(*timeline_start, *timeline_end) - *timeline_start)
                * *source_duration / (*timeline_end - *timeline_start).max(0.000_001);
        if (media.current_time() - desired_source).abs() > 0.08 {
            media.set_current_time(desired_source.max(0.0));
        }
        if playing() && !editor_replay_pending() && timeline < *timeline_end && media.paused() && !media.ended() {
            let _ = media.play();
        }
        let mapped = timeline_metadata.read();
        let mapped_interactions = mapped
            .as_ref()
            .map(|value| value.0.as_slice())
            .unwrap_or(&[]);
        let mapped_plan = mapped.as_ref().and_then(|value| value.1.as_ref());
        apply_editor_auto_zoom(
            effect_recording_active.then_some(mapped_plan).flatten(),
            effect_ticks_per_second,
            timeline,
        );
        apply_editor_pointer_overlay(
            effect_recording_active && effect_pointer_overlay,
            effect_baked_cursor,
            effect_cursor_size_percent,
            mapped_interactions,
            mapped_plan,
            effect_ticks_per_second,
            timeline,
        );
        if let Some(project) = session.read().as_ref().map(|active| &active.project) {
            apply_editor_caption_overlay(project, timeline);
        }
    });
    let next_visual_clip = preview_clip.and_then(|clip| visual_clips
        .iter()
        .position(|candidate| candidate.id == clip.id)
        .and_then(|index| visual_clips.get(index + 1))
        .copied());
    let has_next_visual_clip = next_visual_clip.is_some();
    let asset = preview_clip.and_then(|clip| project
        .assets
        .iter()
        .find(|asset| asset.id == clip.asset_id));
    if preview_clip.is_some() && asset.is_none() {
        return rsx! {
            section { class: "editor-preview editor-preview-empty",
                p { "The selected media is unavailable." }
            }
        };
    };
    let path = asset.and_then(|asset| asset_paths
        .iter()
        .find(|location| location.asset_id == asset.id)
        .map(|location| location.path.as_str()));
    if asset.is_some() && path.is_none() {
        return rsx! {
            section { class: "editor-preview editor-preview-empty",
                p { "The selected media path is unavailable." }
            }
        };
    };
    let source = path.map(editor_asset_source).unwrap_or_default();
    let visual = preview_clip.map(|clip|clip.visual).unwrap_or_default();
    let preview_filter_active=preview_clip.is_some()&&(!video_adjustments.neutral()||preview_clip.is_some_and(|clip|project.clip_video_adjustments.get(&clip.id).is_some_and(|settings|!settings.neutral())));
    let mapped = timeline_metadata.read();
    let auto_zoom = project
        .recording_source_time_at(timeline_ticks)
        .and_then(|_| mapped.as_ref()?.1.as_ref().map(|plan| plan.transform_at(timeline_ticks)))
        .unwrap_or_default();
    let auto_zoom_transition = mapped.as_ref().and_then(|value| value.1.as_ref()).map_or("", |_| {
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
    let clip_timeline_start = preview_clip.map_or(0.0,|clip|clip.timeline_start_ticks as f64 / ticks_per_second);
    let clip_timeline_end = preview_clip.map_or(0.0,|clip|clip.timeline_start_ticks.saturating_add(clip.duration_ticks) as f64 / ticks_per_second);
    let clip_source_start = preview_clip.map_or(0.0,|clip|clip.source_start_ticks as f64 / ticks_per_second);
    let project_duration = project.duration_seconds();
    let replay_video_id=visual_clips.iter().find(|clip|clip.timeline_start_ticks==0&&project.assets.iter().any(|asset|asset.id==clip.asset_id&&asset.kind==AssetKind::Video)).map(|clip|clip.id.clone()).unwrap_or_default();
    let replay_image_id=visual_clips.iter().find(|clip|clip.timeline_start_ticks==0&&project.assets.iter().any(|asset|asset.id==clip.asset_id&&asset.kind==AssetKind::Image)).map(|clip|clip.id.clone()).unwrap_or_default();
    let preview_owner=session.read().as_ref().map(|active|format!("{}:{}",active.output_path,active.native_session_id().unwrap_or_default())).unwrap_or_else(||project.project_id.clone());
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
            editor_asset_source(next_path),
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
    let current_video = preview_clip.map(|clip| EditorPreviewVideo {
        clip_id: clip.id.clone(),
        source: source.clone(),
        timeline_start: clip_timeline_start,
        timeline_end: clip_timeline_end,
        source_start: clip_source_start,
        source_duration: clip.source_duration_ticks() as f64 / ticks_per_second,
        duration: clip_timeline_end - clip_timeline_start,
        project_duration,
        style: media_style.clone(),
        position_x_percent: visual.position_x_milli as f64 / 10.0,
        position_y_percent: visual.position_y_milli as f64 / 10.0,
        scale: visual.scale_milli as f64 / 1_000.0,
        active: true,
        has_next: has_next_visual_clip,
    });
    let next_video = next_video_preview.map(|(clip_id, source, source_start, duration, style)| {
        let next_visual = next_visual_clip.map(|clip| clip.visual).unwrap_or_default();
        EditorPreviewVideo {
            clip_id,
            source,
            timeline_start: clip_timeline_end,
            timeline_end: clip_timeline_end + duration,
            source_start,
            source_duration: next_visual_clip.map(|clip| clip.source_duration_ticks() as f64 / ticks_per_second).unwrap_or(duration),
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
        (current_video, next_video)
    } else {
        (next_video, current_video)
    };
    let camera_preview = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Camera && !track.muted)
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
            let composition = visual.composition.unwrap_or_else(|| kelios_project::default_camera_composition(
                visual.mask, session.read().as_ref().and_then(|active| active.source_aspect_ratio).unwrap_or(preview_aspect_ratio())));
            let (composition_class, composition_style) = Some(composition)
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
                editor_asset_source(camera_path),
                camera_clip.timeline_start_ticks as f64 / ticks_per_second,
                camera_clip
                    .timeline_start_ticks
                    .saturating_add(camera_clip.duration_ticks) as f64
                    / ticks_per_second,
                camera_clip.source_start_ticks as f64 / ticks_per_second,
                camera_clip.source_duration_ticks() as f64 / ticks_per_second,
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
    let media_overlays = project
        .tracks
        .iter()
        .filter(|track| matches!(track.kind, TrackKind::Media | TrackKind::Stickers) && !track.muted)
        .flat_map(|track| &track.clips)
        .filter(|overlay| {
            timeline_ticks >= overlay.timeline_start_ticks
                && timeline_ticks
                    < overlay.timeline_start_ticks.saturating_add(overlay.duration_ticks)
        })
        .filter_map(|overlay| {
            let asset = project.assets.iter().find(|asset| {
                asset.id == overlay.asset_id
                    && matches!(asset.kind, AssetKind::Video | AssetKind::Image)
            })?;
            let path = asset_paths
                .iter()
                .find(|location| location.asset_id == asset.id)?
                .path
                .as_str();
            let visual = active_element_drag
                .as_ref()
                .filter(|drag| drag.clip_id == overlay.id)
                .map(|drag| drag.current)
                .unwrap_or(overlay.visual);
            let visual=if read_only {visual}else{element_editor::preview_visual(&overlay.id,visual)};
            let is_element = project
                .tracks
                .iter()
                .find(|track| track.clips.iter().any(|clip| clip.id == overlay.id))
                .is_some_and(|track| track.kind == TrackKind::Stickers);
            Some((
                overlay.id.clone(),
                asset.kind,
                editor_asset_source(path),
                overlay.timeline_start_ticks as f64 / ticks_per_second,
                overlay.timeline_start_ticks.saturating_add(overlay.duration_ticks) as f64
                    / ticks_per_second,
                overlay.source_start_ticks as f64 / ticks_per_second,
                overlay.source_duration_ticks() as f64 / ticks_per_second,
                overlay.duration_ticks,
                visual,
                is_element,
                overlay.id == selected_clip,
                preview_overlay_style(visual, is_element, overlay.timeline_start_ticks, overlay.duration_ticks, timeline_ticks),
                format!(
                    "{}clip-path: inset({:.2}% {:.2}% {:.2}% {:.2}%);",
                    if visual.composition.is_some() {"height:100%;object-fit:cover;"}else{""},
                    visual.crop_top as f64 / 100.0,
                    visual.crop_right as f64 / 100.0,
                    visual.crop_bottom as f64 / 100.0,
                    visual.crop_left as f64 / 100.0,
                ),
            ))
        })
        .collect::<Vec<_>>();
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
                editor_asset_source(path),
                annotation_clip.timeline_start_ticks,
                annotation_clip
                    .timeline_start_ticks
                    .saturating_add(annotation_clip.duration_ticks),
                annotation_clip.source_start_ticks,
                annotation_clip.source_duration_ticks(),
            ))
        });
    let mut audio_previews = Vec::new();
    for (track, audio_clip, audio_asset) in project.audio_clips() {
            let Some(audio_path) = asset_paths
                .iter()
                .find(|location| location.asset_id == audio_asset.id)
                .map(|location| location.path.as_str())
            else {
                continue;
            };
            audio_previews.push(EditorPreviewAudio {
                key: audio_clip.id.clone(),
                source: editor_asset_source(audio_path),
                timeline_start: audio_clip.timeline_start_ticks as f64 / ticks_per_second,
                timeline_end: audio_clip
                    .timeline_start_ticks
                    .saturating_add(audio_clip.duration_ticks) as f64
                    / ticks_per_second,
                source_start: audio_clip.source_start_ticks as f64 / ticks_per_second,
                source_duration: audio_clip.source_duration_ticks() as f64 / ticks_per_second,
                volume: f64::from(audio_clip.audio.gain_milli) / 1_000.0,
                muted: track.muted || audio_clip.audio.muted,
                fade_in: audio_clip.audio.fade_in_ticks as f64 / ticks_per_second,
                fade_out: audio_clip.audio.fade_out_ticks as f64 / ticks_per_second,
            });
    }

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
    let canvas_padding = project.output_canvas.padding_percent;

    rsx! {
        section {
            id: "editor-video-preview",
            "data-project-duration": "{project_duration}",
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
                    "data-canvas-ambient":if has_ambient {"video"}else{"color"},
                    canvas_background::AmbientPreview {settings:project.output_canvas.ambient,error}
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
                    for (overlay_id, overlay_kind, overlay_source, overlay_start, overlay_end, overlay_source_start, overlay_source_duration, overlay_duration, overlay_visual, is_element, selected, overlay_shell_style, overlay_media_style) in media_overlays {
                        {
                            let element_id = preview_element_id(&overlay_id);
                            let select_id = overlay_id.clone();
                            let move_id = overlay_id.clone();
                            let update_id = overlay_id.clone();
                            let finish_id = overlay_id.clone();
                            let cancel_id = overlay_id.clone();
                            let lost_id = overlay_id.clone();
                            let resize_id = overlay_id.clone();
                            let edit_id = overlay_id.clone();
                            let context_id = overlay_id.clone();
                            let [selection_x, selection_y, selection_w, selection_h] = project.tracks.iter().flat_map(|track| &track.clips).find(|clip| clip.id == overlay_id)
                                .and_then(|clip| project.element_designs.get(&clip.asset_id)).and_then(|design| design.bounds)
                                .unwrap_or([0,0,10_000,10_000]);
                            rsx! { div {
                                key: "{overlay_id}",
                                id: "{element_id}",
                                class: if is_element && selected { "editor-preview-overlay-shell element selected" } else if is_element { "editor-preview-overlay-shell element" } else if overlay_visual.composition.is_some() {"editor-preview-overlay-shell recorded-camera"}else{ "editor-preview-overlay-shell" },
                                style: "{overlay_shell_style}",
                                onclick: move |event| { if is_element { event.stop_propagation(); } },
                                oncontextmenu:move |event| {
                                    if !is_element || read_only {return;}
                                    event.prevent_default(); event.stop_propagation();
                                    on_select_clip.call(context_id.clone());
                                    let point=event.data().client_coordinates();
                                    element_editor::request_element_menu(context_id.clone(),point.x,point.y);
                                },
                                ondoubleclick: move |event| {
                                    if is_element && !read_only { event.stop_propagation(); on_edit_element.call(edit_id.clone()); }
                                },
                                onpointerdown: move |event| {
                                    if !is_element || read_only { return; }
                                    if !event.data().held_buttons().contains(dioxus::html::input_data::MouseButton::Primary) { return; }
                                    event.stop_propagation();
                                    event.prevent_default();
                                    on_select_clip.call(select_id.clone());
                                    let coordinates = event.data().client_coordinates();
                                    begin_preview_element_drag(
                                        element_drag,
                                        move_id.clone(),
                                        event.data().pointer_id(),
                                        coordinates.x,
                                        coordinates.y,
                                        PreviewElementDragKind::Move,
                                        overlay_visual,
                                        overlay_duration,
                                    );
                                },
                                onpointermove: move |event| {
                                    if !event.data().held_buttons().contains(dioxus::html::input_data::MouseButton::Primary) {
                                        finish_preview_element_drag(element_drag, &update_id, event.data().pointer_id(), on_edit);
                                        return;
                                    }
                                    let coordinates = event.data().client_coordinates();
                                    update_preview_element_drag(
                                        element_drag,
                                        &update_id,
                                        event.data().pointer_id(),
                                        coordinates.x,
                                        coordinates.y,
                                    );
                                },
                                onpointerup: move |event| finish_preview_element_drag(
                                    element_drag,
                                    &finish_id,
                                    event.data().pointer_id(),
                                    on_edit,
                                ),
                                onpointercancel: move |event| finish_preview_element_drag(
                                    element_drag,
                                    &cancel_id,
                                    event.data().pointer_id(),
                                    on_edit,
                                ),
                                onlostpointercapture: move |event| finish_preview_element_drag(
                                    element_drag, &lost_id, event.data().pointer_id(), on_edit,
                                ),
                                if overlay_kind == AssetKind::Image {
                                    img {
                                        class: "editor-preview-overlay-media",
                                        src: "{overlay_source}",
                                        style: "{overlay_media_style}",
                                        alt: if is_element { "Element" } else { "Imported image" }
                                    }
                                } else {
                                    video {
                                        class: "editor-preview-overlay-media",
                                        src: "{overlay_source}",
                                        style: "{overlay_media_style}",
                                        preload: "auto",
                                        muted: true,
                                        "data-timeline-start": "{overlay_start}",
                                        "data-timeline-end": "{overlay_end}",
                                        "data-source-start": "{overlay_source_start}",
                                        "data-source-duration": "{overlay_source_duration}",
                                        "data-duration": "{overlay_end - overlay_start}",
                                        onloadedmetadata: move |_| {
                                            seek_editor_media_to_timeline(playhead_seconds(), playing());
                                        }
                                    }
                                }
                                if is_element && !read_only {
                                    div { class: if selected {"editor-preview-element-hit selected"}else{"editor-preview-element-hit"},
                                        style:format!("left:{}%;top:{}%;width:{}%;height:{}%;",f64::from(selection_x)/100.0,f64::from(selection_y)/100.0,f64::from(selection_w)/100.0,f64::from(selection_h)/100.0),
                                if selected {
                                    button {
                                        class: "editor-preview-element-resize",
                                        title: "Resize element",
                                        aria_label: "Resize element",
                                        onpointerdown: move |event| {
                                            if !event.data().held_buttons().contains(dioxus::html::input_data::MouseButton::Primary) { return; }
                                            event.stop_propagation();
                                            event.prevent_default();
                                            let coordinates = event.data().client_coordinates();
                                            begin_preview_element_drag(
                                                element_drag,
                                                resize_id.clone(),
                                                event.data().pointer_id(),
                                                coordinates.x,
                                                coordinates.y,
                                                PreviewElementDragKind::Resize,
                                                overlay_visual,
                                                overlay_duration,
                                            );
                                        }
                                    }
                                }
                                    }
                                }
                            } }
                        }
                    }
                    if let Some((camera_source, camera_timeline_start, camera_timeline_end, camera_source_start, camera_source_duration, camera_style, camera_mask_class)) = camera_preview {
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
                                        if playing()&&!editor_replay_pending() {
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
                    div {
                        id: "editor-preview-caption",
                        class: match project.caption_style {
                            kelios_project::CaptionStyle::Box => "editor-preview-caption style-box",
                            kelios_project::CaptionStyle::Outline => "editor-preview-caption style-outline",
                            kelios_project::CaptionStyle::Minimal => "editor-preview-caption style-minimal",
                        },
                        aria_hidden: "true"
                    }
                }
                if !project.has_timeline_content() {
                    div {class:"editor-preview-empty-prompt",role:"status",
                        p {"Your timeline is empty"}
                        span {"Add media or audio to get started. You can also Undo the deletion."}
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
                if !license.access().high_export && project.has_timeline_content() {
                    div {class:"editor-export-watermark",aria_hidden:"true",
                        dangerous_inner_html:kelios_project::EXPORT_WATERMARK_SVG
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
                div {
                    class: "editor-preview-fullscreen-controls",
                    onclick: move |event| event.stop_propagation(),
                    span { class: "editor-preview-fullscreen-time", "data-editor-playback-clock": "true", "data-clock-milliseconds": "false",
                        {format!(
                            "{} / {}",
                            fmt_timeline_time(timeline_seconds, false),
                            fmt_timeline_time(project_duration, false),
                        )}
                    }
                    input {
                        class: "editor-preview-fullscreen-scrubber",
                        r#type: "range",
                        min: "0",
                        max: "{project_duration.max(0.001)}",
                        step: "0.001",
                        value: "{timeline_seconds}",
                        aria_label: "Preview position",
                        oninput: move |event| {
                            let Ok(target) = event.value().parse::<f64>() else {
                                return;
                            };
                            seek_editor_preview(
                                target - playhead_seconds(),
                                project_duration,
                                playhead_seconds,
                                playing,
                            );
                        }
                    }
                    div { class: "editor-preview-fullscreen-transport",
                        button {
                            class: "editor-transport-button",
                            title: "Back 10 seconds",
                            aria_label: "Back 10 seconds",
                            disabled: !project.has_timeline_content(),
                            onclick: move |_| seek_editor_preview(
                                -10.0, project_duration, playhead_seconds, playing,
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
                                10.0, project_duration, playhead_seconds, playing,
                            ),
                            FastForward { size: 18, stroke_width: 2 }
                        }
                    }
                    button {
                        class: "editor-preview-fullscreen-toggle",
                        title: "Exit fullscreen preview",
                        aria_label: "Exit fullscreen preview",
                        aria_pressed: "true",
                        onclick: move |_| toggle_editor_preview_fullscreen(preview_fullscreen),
                        Minimize2 { size: 19, stroke_width: 2 }
                    }
                }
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
