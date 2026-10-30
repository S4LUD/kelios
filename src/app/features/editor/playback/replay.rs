use super::*;

pub(crate) fn freeze_editor_preview_frame() {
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
    let adjusted = document
        .get_element_by_id("editor-preview-adjusted-frame")
        .and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok())
        .filter(|canvas| {
            canvas.style().get_property_value("display").ok().as_deref() == Some("block")
                && canvas.width() > 0
        });
    let drawn = if let Some(adjusted) = adjusted {
        context.draw_image_with_html_canvas_element(&adjusted, 0.0, 0.0)
    } else {
        context.draw_image_with_html_video_element(&video, 0.0, 0.0)
    };
    if drawn.is_err() {
        return;
    }
    if let Some(style) = video.get_attribute("style") {
        let _ = canvas.set_attribute("style", &style);
    }
    canvas.set_class_name("editor-preview-freeze-frame visible");
    let _ = canvas.set_attribute("data-release-frames", "2");
}

pub(crate) fn release_editor_preview_frame(media: &web_sys::HtmlMediaElement) {
    if editor_replay_pending()
        || media.seeking()
        || media.ended()
        || media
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

pub(crate) fn editor_replay_pending() -> bool {
    web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("editor-video-preview"))
        .is_some_and(|root| root.has_attribute("data-replay-pending"))
}

#[derive(Clone, Copy)]
pub(crate) struct EditorPlaybackFeedback {
    pub error: Signal<String>,
}

pub(super) fn preview_replay_requested(duration: f64, timeline: f64, playhead: f64) -> bool {
    duration.is_finite()
        && duration > 0.0
        && (timeline >= duration - 0.001 || playhead >= duration - 0.001)
}

pub(super) fn replay_frame_ready(
    expected_clip: &str,
    actual_clip: &str,
    ready_state: u16,
    seeking: bool,
    ended: bool,
    current: f64,
    source_start: f64,
) -> bool {
    expected_clip == actual_clip
        && ready_state >= 2
        && !seeking
        && !ended
        && current.is_finite()
        && (current - source_start).abs() <= 0.08
}

pub(super) fn restart_editor_preview(mut playing: Signal<bool>, mut playhead: Signal<f64>) {
    let feedback = try_consume_context::<EditorPlaybackFeedback>();
    let Some(root) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("editor-video-preview"))
    else {
        return;
    };
    // Capture before changing the playhead/source or requesting an ended media
    // element to play (which can implicitly rewind it outside retained trims).
    freeze_editor_preview_frame();
    for media in [editor_preview_media(),editor_preview_next_media()].into_iter().flatten() {
        let _=media.remove_attribute("data-handoff-catching-up");
        let _=media.remove_attribute("data-handoff");
        let _=media.remove_attribute("data-handoff-key");
    }
    let generation = root
        .get_attribute("data-replay-generation")
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0)
        .wrapping_add(1)
        .to_string();
    let _ = root.set_attribute("data-replay-generation", &generation);
    let _ = root.set_attribute("data-replay-pending", &generation);
    let owner = root.get_attribute("data-project-owner");
    let expected = root
        .get_attribute("data-replay-video-id")
        .unwrap_or_default();
    let expected_image = root
        .get_attribute("data-replay-image-id")
        .unwrap_or_default();
    if let Some(media) = editor_preview_media() {
        let _ = media.pause();
    }
    if let Some(media) = editor_preview_next_media() {
        let _ = media.pause();
    }
    begin_pause_at_position(0.0);
    playhead.set(0.0);
    playing.set(true);
    seek_editor_media_to_timeline(0.0, false);
    dioxus::dioxus_core::Runtime::current().in_scope(playing.origin_scope(),||{spawn(async move {
        let started=js_sys::Date::now();let mut ready_frames=0;
        loop {
            next_animation_frame().await;
            if !root.is_connected()||root.get_attribute("data-replay-pending").as_deref()!=Some(generation.as_str()){return;}
            if root.get_attribute("data-project-owner")!=owner || root.get_attribute("data-replay-video-id").unwrap_or_default()!=expected || root.get_attribute("data-replay-image-id").unwrap_or_default()!=expected_image || !playing() || playhead().abs()>0.001 {
                let _=root.remove_attribute("data-replay-pending");clear_editor_preview_freeze();return;
            }
            let media=editor_preview_media();
            let ready=if !expected_image.is_empty(){web_sys::window().and_then(|window|window.document()).and_then(|document|document.query_selector("#editor-preview-content > img.editor-preview-media").ok().flatten()).and_then(|image|image.dyn_into::<web_sys::HtmlImageElement>().ok()).is_some_and(|image|image.get_attribute("data-clip-id").as_deref()==Some(expected_image.as_str())&&image.complete()&&image.natural_width()>0)}
                else if expected.is_empty(){true}else{media.as_ref().is_some_and(|media|replay_frame_ready(&expected,&media.get_attribute("data-clip-id").unwrap_or_default(),media.ready_state(),media.seeking(),media.ended(),media.current_time(),editor_media_number(media,"data-source-start")))};
            ready_frames=if ready{ready_frames+1}else{0};
            if ready_frames>=2 {
                let _=root.remove_attribute("data-replay-pending");
                begin_pause_at_position(0.0);
                seek_editor_media_to_timeline(0.0,true);
                if let Some(media)=media {if !expected.is_empty()&&!editor_timeline_holding(){let _=media.play();}}
                if expected.is_empty(){clear_editor_preview_freeze();}
                return;
            }
            if js_sys::Date::now()-started>10_000.0 {
                let _=root.remove_attribute("data-replay-pending");playing.set(false);clear_editor_preview_freeze();
                if let Some(mut feedback)=feedback{feedback.error.set("Could not prepare the first preview frame. Check that the source is available and try Play again.".into());}return;
            }
        }
    });});
}

fn clear_editor_preview_freeze() {
    if let Some(canvas) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("editor-preview-freeze-frame"))
    {
        canvas.set_class_name("editor-preview-freeze-frame");
        let _ = canvas.remove_attribute("style");
    }
}
