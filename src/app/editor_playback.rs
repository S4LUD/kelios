use super::*;

pub(super) fn editor_preview_slot_media(slot_id: &str) -> Option<web_sys::HtmlMediaElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id(slot_id)?
        .dyn_into::<web_sys::HtmlMediaElement>()
        .ok()
}

pub(super) fn editor_preview_media() -> Option<web_sys::HtmlMediaElement> {
    web_sys::window()?
        .document()?
        .query_selector("[data-editor-video-active=\"true\"]")
        .ok()??
        .dyn_into::<web_sys::HtmlMediaElement>()
        .ok()
}

pub(super) fn editor_preview_next_media() -> Option<web_sys::HtmlMediaElement> {
    web_sys::window()?
        .document()?
        .query_selector("[data-editor-video-active=\"false\"][src]")
        .ok()??
        .dyn_into::<web_sys::HtmlMediaElement>()
        .ok()
}

pub(super) fn editor_preview_camera() -> Option<web_sys::HtmlMediaElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id("editor-preview-camera")?
        .dyn_into::<web_sys::HtmlMediaElement>()
        .ok()
}

pub(super) fn position_editor_camera_overlay() {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(stage) = document
        .query_selector(".editor-preview-stage")
        .ok()
        .flatten()
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    else {
        return;
    };
    let Some(screen) =
        editor_preview_media().and_then(|media| media.dyn_into::<web_sys::HtmlVideoElement>().ok())
    else {
        return;
    };
    let stage_width = f64::from(stage.client_width());
    let stage_height = f64::from(stage.client_height());
    let video_width = f64::from(screen.video_width());
    let video_height = f64::from(screen.video_height());
    if stage_width <= 0.0 || stage_height <= 0.0 || video_width <= 0.0 || video_height <= 0.0 {
        return;
    }
    let video_aspect = video_width / video_height;
    let stage_aspect = stage_width / stage_height;
    let (content_width, content_height) = if stage_aspect > video_aspect {
        (stage_height * video_aspect, stage_height)
    } else {
        (stage_width, stage_width / video_aspect)
    };
    let inset_x = ((stage_width - content_width) / 2.0).max(0.0);
    let inset_y = ((stage_height - content_height) / 2.0).max(0.0);
    let camera_width = (content_width * 0.24)
        .clamp(120.0_f64.min(content_width * 0.4), 320.0)
        .min(content_width * 0.4);
    let camera_max_height = content_height * 0.34;
    let _ = stage.set_attribute(
        "style",
        &format!(
            "--preview-inset-x: {inset_x:.2}px; --preview-inset-y: {inset_y:.2}px; --preview-camera-width: {camera_width:.2}px; --preview-camera-max-height: {camera_max_height:.2}px;"
        ),
    );
}

pub(super) fn freeze_editor_preview_frame() {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(video) = document
        .query_selector("[data-editor-video-active=\"true\"]")
        .ok()
        .flatten()
        .and_then(|element| element.dyn_into::<web_sys::HtmlVideoElement>().ok())
    else {
        return;
    };
    if video.video_width() == 0 || video.video_height() == 0 {
        return;
    }
    let Some(canvas) = document
        .get_element_by_id("editor-preview-freeze-frame")
        .and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok())
    else {
        return;
    };
    canvas.set_width(video.video_width());
    canvas.set_height(video.video_height());
    let Ok(Some(context)) = canvas.get_context("2d") else {
        return;
    };
    let Ok(context) = context.dyn_into::<web_sys::CanvasRenderingContext2d>() else {
        return;
    };
    if context
        .draw_image_with_html_video_element(&video, 0.0, 0.0)
        .is_err()
    {
        return;
    }
    if let Some(style) = video.get_attribute("style") {
        let _ = canvas.set_attribute("style", &style);
    }
    canvas.set_class_name("editor-preview-freeze-frame visible");
    let _ = canvas.set_attribute("data-release-frames", "2");
}

pub(super) fn release_editor_preview_frame(media: &web_sys::HtmlMediaElement) {
    if media
        .get_attribute("class")
        .is_some_and(|classes| classes.contains("editor-preview-media-buffered"))
        || media.ready_state() < 2
    {
        return;
    }
    let Some(canvas) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("editor-preview-freeze-frame"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok())
    else {
        return;
    };
    if canvas.class_name() != "editor-preview-freeze-frame visible" {
        return;
    }
    let remaining = canvas
        .get_attribute("data-release-frames")
        .and_then(|value| value.parse::<u8>().ok())
        .unwrap_or(0);
    if remaining == 0 {
        canvas.set_class_name("editor-preview-freeze-frame");
        let _ = canvas.remove_attribute("style");
    } else {
        let _ = canvas.set_attribute("data-release-frames", &(remaining - 1).to_string());
    }
}

pub(super) fn editor_preview_master_audio() -> Option<web_sys::HtmlMediaElement> {
    let document = web_sys::window()?.document()?;
    let elements = document.query_selector_all(".editor-preview-audio").ok()?;
    let mut fallback = None;
    for index in 0..elements.length() {
        let Some(audio) = elements
            .item(index)
            .and_then(|node| node.dyn_into::<web_sys::HtmlMediaElement>().ok())
        else {
            continue;
        };
        if audio.get_attribute("data-muted").as_deref() == Some("true")
            || audio.get_attribute("data-active").as_deref() != Some("true")
        {
            continue;
        }
        if !audio.paused() && !audio.ended() {
            return Some(audio);
        }
        if fallback.is_none() {
            fallback = Some(audio);
        }
    }
    fallback
}

pub(super) fn editor_audio_timeline_seconds(audio: &web_sys::HtmlMediaElement) -> f64 {
    let timeline_start = editor_media_number(audio, "data-timeline-start");
    let timeline_end = editor_media_number(audio, "data-timeline-end");
    let source_start = editor_media_number(audio, "data-source-start");
    (timeline_start + (audio.current_time() - source_start).max(0.0))
        .clamp(timeline_start, timeline_end)
}

pub(super) fn editor_playback_timeline_seconds() -> Option<f64> {
    editor_preview_master_audio()
        .map(|audio| editor_audio_timeline_seconds(&audio))
        .or_else(|| editor_preview_media().map(|media| editor_media_timeline_seconds(&media)))
}

pub(super) fn advance_editor_visual_boundary(
    timeline_seconds: f64,
    mut active_video_slot: Signal<bool>,
) -> Option<f64> {
    let media = editor_preview_media()?;
    let next = editor_preview_next_media()?;
    let timeline_end = editor_media_number(&media, "data-timeline-end");
    if timeline_seconds < timeline_end {
        return None;
    }

    let next_duration = editor_media_number(&next, "data-duration");
    let overshoot = (timeline_seconds - timeline_end).clamp(0.0, next_duration.max(0.0));
    let next_source_start = editor_media_number(&next, "data-source-start");
    let desired_source = next_source_start + overshoot;
    if (next.current_time() - desired_source).abs() > 0.035 {
        let _ = next.set_attribute("data-ready", "false");
        let _ = next.remove_attribute("data-handoff");
        let _ = next.set_attribute(
            "class",
            "editor-preview-media editor-preview-media-buffered",
        );
        next.set_current_time(desired_source);
        return None;
    }
    if next.get_attribute("data-ready").as_deref() != Some("true") || next.ready_state() < 2 {
        return None;
    }

    if next.get_attribute("data-handoff").as_deref() != Some("primed") {
        // `visibility: hidden` videos are not reliably painted by WebView2 even when
        // HAVE_CURRENT_DATA is reported. Composite one decoded frame underneath the
        // outgoing clip first, then promote it on the next animation frame.
        let _ = next.play();
        let _ = next.set_attribute(
            "class",
            "editor-preview-media editor-preview-media-underlay",
        );
        let _ = next.set_attribute("data-handoff", "primed");
        return None;
    }

    // Audio is deliberately untouched here: visual cuts must never restart the
    // continuous clock.
    freeze_editor_preview_frame();
    let _ = next.remove_attribute("data-handoff");
    let _ = next.set_attribute("class", "editor-preview-media");
    let _ = media.set_attribute(
        "class",
        "editor-preview-media editor-preview-media-buffered",
    );
    let _ = media.set_attribute("data-editor-video-active", "false");
    let _ = next.set_attribute("data-editor-video-active", "true");
    active_video_slot.set(!active_video_slot());
    Some(timeline_seconds)
}

pub(super) fn sync_editor_preview_video(timeline_seconds: f64) {
    position_editor_camera_overlay();
    sync_editor_preview_camera(timeline_seconds);
    let Some(media) = editor_preview_media() else {
        return;
    };
    let timeline_start = editor_media_number(&media, "data-timeline-start");
    let timeline_end = editor_media_number(&media, "data-timeline-end");
    if timeline_seconds < timeline_start || timeline_seconds >= timeline_end {
        media.set_playback_rate(1.0);
        return;
    }
    release_editor_preview_frame(&media);

    let video_timeline = editor_media_timeline_seconds(&media);
    let drift = timeline_seconds - video_timeline;
    if drift.abs() > 0.25 {
        let source_start = editor_media_number(&media, "data-source-start");
        media.set_current_time(source_start + (timeline_seconds - timeline_start));
        media.set_playback_rate(1.0);
    } else {
        // Correct small decoder drift gradually. The audio clock is never rate-shifted,
        // so cut boundaries cannot create an audible pitch change or crack.
        media.set_playback_rate((1.0 + drift * 0.12).clamp(0.98, 1.02));
    }
}

pub(super) fn sync_editor_preview_camera(timeline_seconds: f64) {
    let Some(camera) = editor_preview_camera() else {
        return;
    };
    let timeline_start = editor_media_number(&camera, "data-timeline-start");
    let timeline_end = editor_media_number(&camera, "data-timeline-end");
    if camera.get_attribute("data-playback-enabled").as_deref() != Some("true")
        || timeline_seconds < timeline_start
        || timeline_seconds >= timeline_end
    {
        let _ = camera.pause();
        return;
    }
    let camera_timeline = editor_media_timeline_seconds(&camera);
    let drift = timeline_seconds - camera_timeline;
    if drift.abs() > 0.25 {
        let source_start = editor_media_number(&camera, "data-source-start");
        camera.set_current_time(source_start + timeline_seconds - timeline_start);
        camera.set_playback_rate(1.0);
    } else {
        camera.set_playback_rate((1.0 + drift * 0.12).clamp(0.98, 1.02));
    }
    if camera.paused() && !camera.ended() {
        let _ = camera.play();
    }
}

pub(super) fn editor_media_number(media: &web_sys::HtmlMediaElement, name: &str) -> f64 {
    media
        .get_attribute(name)
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or(0.0)
}

pub(super) fn editor_media_timeline_seconds(media: &web_sys::HtmlMediaElement) -> f64 {
    let timeline_start = editor_media_number(media, "data-timeline-start");
    let timeline_end = editor_media_number(media, "data-timeline-end");
    let source_start = editor_media_number(media, "data-source-start");
    (timeline_start + (media.current_time() - source_start).max(0.0))
        .clamp(timeline_start, timeline_end)
}

pub(super) fn seek_editor_media_to_timeline(timeline_seconds: f64, playing: bool) {
    let Some(media) = editor_preview_media() else {
        sync_editor_preview_audio(timeline_seconds, playing, true);
        return;
    };
    let timeline_start = editor_media_number(&media, "data-timeline-start");
    let timeline_end = editor_media_number(&media, "data-timeline-end");
    if timeline_seconds >= timeline_start && timeline_seconds <= timeline_end {
        let source_start = editor_media_number(&media, "data-source-start");
        media.set_current_time(source_start + (timeline_seconds - timeline_start));
    }
    if let Some(camera) = editor_preview_camera() {
        let camera_start = editor_media_number(&camera, "data-timeline-start");
        let camera_end = editor_media_number(&camera, "data-timeline-end");
        if timeline_seconds >= camera_start && timeline_seconds <= camera_end {
            let source_start = editor_media_number(&camera, "data-source-start");
            camera.set_current_time(source_start + timeline_seconds - camera_start);
            if playing && camera.paused() && !camera.ended() {
                let _ = camera.play();
            }
        } else {
            let _ = camera.pause();
        }
    }
    sync_editor_preview_audio(timeline_seconds, playing, true);
}

pub(super) fn sync_editor_preview_audio(timeline_seconds: f64, playing: bool, force_seek: bool) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Ok(elements) = document.query_selector_all(".editor-preview-audio") else {
        return;
    };
    for index in 0..elements.length() {
        let Some(audio) = elements
            .item(index)
            .and_then(|node| node.dyn_into::<web_sys::HtmlMediaElement>().ok())
        else {
            continue;
        };
        let number = |name: &str| {
            audio
                .get_attribute(name)
                .and_then(|value| value.parse::<f64>().ok())
                .unwrap_or(0.0)
        };
        let timeline_start = number("data-timeline-start");
        let timeline_end = number("data-timeline-end");
        let volume = number("data-volume").clamp(0.0, 1.0);
        let muted = audio
            .get_attribute("data-muted")
            .is_some_and(|value| value == "true");
        audio.set_volume(volume);
        audio.set_muted(muted);
        let active = timeline_seconds >= timeline_start && timeline_seconds < timeline_end;
        let _ = audio.set_attribute("data-active", if active { "true" } else { "false" });
        if !active {
            audio.set_playback_rate(1.0);
            let _ = audio.pause();
            continue;
        }
        let desired_time = number("data-source-start") + (timeline_seconds - timeline_start);
        if force_seek {
            audio.set_current_time(desired_time.max(0.0));
        }
        audio.set_playback_rate(1.0);
        audio.set_volume(number("data-volume").clamp(0.0, 1.0));
        audio.set_muted(audio.get_attribute("data-muted").as_deref() == Some("true"));
        if playing {
            if audio.paused() && !audio.ended() {
                let _ = audio.play();
            }
        } else {
            let _ = audio.pause();
        }
    }
}

pub(super) fn toggle_editor_preview(mut playing: Signal<bool>, mut playhead_seconds: Signal<f64>) {
    if playing() {
        let media = editor_preview_media();
        let timeline_seconds =
            editor_playback_timeline_seconds().unwrap_or_else(|| playhead_seconds());
        playhead_seconds.set(timeline_seconds);
        playing.set(false);
        if let Some(media) = media {
            let _ = media.pause();
        }
        if let Some(next) = editor_preview_next_media() {
            let _ = next.pause();
        }
        if let Some(camera) = editor_preview_camera() {
            let _ = camera.set_attribute("data-playback-enabled", "false");
            let _ = camera.pause();
        }
        if let Some(canvas) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("editor-preview-freeze-frame"))
        {
            canvas.set_class_name("editor-preview-freeze-frame");
            let _ = canvas.remove_attribute("style");
        }
        sync_editor_preview_audio(timeline_seconds, false, false);
        return;
    }

    let Some(media) = editor_preview_media() else {
        playhead_seconds.set(0.0);
        playing.set(true);
        sync_editor_preview_audio(0.0, true, true);
        return;
    };
    playing.set(true);
    let timeline_seconds = editor_media_timeline_seconds(&media);
    let project_duration = editor_media_number(&media, "data-project-duration");
    if project_duration > 0.0 && timeline_seconds >= project_duration - 0.001 {
        playhead_seconds.set(0.0);
        seek_editor_media_to_timeline(0.0, true);
        return;
    }
    sync_editor_preview_audio(timeline_seconds, true, true);
    if let Some(camera) = editor_preview_camera() {
        let _ = camera.set_attribute("data-playback-enabled", "true");
    }
    sync_editor_preview_camera(timeline_seconds);
    let _ = media.play();
}

pub(super) fn seek_editor_preview(
    seconds: f64,
    duration_seconds: f64,
    mut playhead_seconds: Signal<f64>,
    playing: Signal<bool>,
) {
    let target = (playhead_seconds() + seconds).clamp(0.0, duration_seconds);
    playhead_seconds.set(target);
    seek_editor_media_to_timeline(target, playing());
}

pub(super) fn sync_editor_playhead_position() -> Option<f64> {
    let media = editor_preview_media()?;
    let duration = editor_media_number(&media, "data-project-duration");
    if duration <= 0.0 {
        return None;
    }
    let timeline_seconds = editor_playback_timeline_seconds()?;
    let position = (timeline_seconds * 100.0 / duration).clamp(0.0, 100.0);
    if let Some(timeline) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("editor-timeline"))
    {
        let _ = timeline.set_attribute("style", &format!("--playhead-position: {position:.5}%;"));
    }
    Some(timeline_seconds)
}
