use super::*;

pub(crate) fn sync_editor_audio_tail(timeline: f64) {
    if let Some(cover) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("editor-preview-audio-tail"))
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let end = cover
            .get_attribute("data-video-end")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(f64::INFINITY);
        let _ = cover
            .style()
            .set_property("display", if timeline >= end { "block" } else { "none" });
    }
}

pub(crate) fn advance_editor_visual_boundary(
    timeline_seconds: f64,
    mut active_video_slot: Signal<bool>,
) -> Option<f64> {
    let media = editor_preview_media()?;
    let next = editor_preview_next_media()?;
    let timeline_end = editor_media_number(&media, "data-timeline-end");
    if timeline_seconds < timeline_end {
        return None;
    }
    let next_start = editor_media_number(&next, "data-timeline-start");
    if timeline_seconds < next_start {
        let _ = media.pause();
        let _ = next.pause();
        return None;
    }

    let next_duration = editor_media_number(&next, "data-duration");
    let overshoot = (timeline_seconds - next_start).clamp(0.0, next_duration.max(0.0));
    let next_source_start = editor_media_number(&next, "data-source-start");
    let desired_source = next_source_start + overshoot * editor_media_rate(&next);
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

pub(crate) fn sync_editor_preview_video(timeline_seconds: f64) {
    sync_editor_audio_tail(timeline_seconds);
    position_editor_camera_overlay();
    sync_editor_preview_camera(timeline_seconds);
    sync_editor_preview_overlays(timeline_seconds);
    let Some(media) = editor_preview_media() else {
        return;
    };
    let timeline_start = editor_media_number(&media, "data-timeline-start");
    let timeline_end = editor_media_number(&media, "data-timeline-end");
    if timeline_seconds < timeline_start || timeline_seconds >= timeline_end {
        if timeline_seconds >= timeline_end
            && media.get_attribute("data-has-next").as_deref() != Some("true")
        {
            let _ = media.pause();
        }
        media.set_playback_rate(editor_media_rate(&media));
        return;
    }
    release_editor_preview_frame(&media);

    let video_timeline = editor_media_timeline_seconds(&media);
    let drift = timeline_seconds - video_timeline;
    if drift.abs() > 0.25 {
        let source_start = editor_media_number(&media, "data-source-start");
        media.set_current_time(
            source_start + (timeline_seconds - timeline_start) * editor_media_rate(&media),
        );
        media.set_playback_rate(editor_media_rate(&media));
    } else {
        // Correct small decoder drift gradually. The audio clock is never rate-shifted,
        // so cut boundaries cannot create an audible pitch change or crack.
        let rate = editor_media_rate(&media);
        media.set_playback_rate(rate * (1.0 + drift * 0.12).clamp(0.98, 1.02));
    }
}

fn sync_editor_preview_overlays(timeline_seconds: f64) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Ok(elements) = document.query_selector_all("video.editor-preview-overlay-media") else {
        return;
    };
    for index in 0..elements.length() {
        let Some(media) = elements
            .item(index)
            .and_then(|node| node.dyn_into::<web_sys::HtmlMediaElement>().ok())
        else {
            continue;
        };
        let start = editor_media_number(&media, "data-timeline-start");
        let end = editor_media_number(&media, "data-timeline-end");
        if timeline_seconds < start || timeline_seconds >= end {
            let _ = media.pause();
            continue;
        }
        let current = editor_media_timeline_seconds(&media);
        let drift = timeline_seconds - current;
        if drift.abs() > 0.2 {
            media.set_current_time(
                editor_media_number(&media, "data-source-start")
                    + (timeline_seconds - start) * editor_media_rate(&media),
            );
            media.set_playback_rate(editor_media_rate(&media));
        } else {
            media.set_playback_rate(
                editor_media_rate(&media) * (1.0 + drift * 0.12).clamp(0.98, 1.02),
            );
        }
        if media.paused() && !media.ended() {
            let _ = media.play();
        }
    }
}

pub(crate) fn sync_editor_preview_camera(timeline_seconds: f64) {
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
        camera.set_current_time(
            source_start + (timeline_seconds - timeline_start) * editor_media_rate(&camera),
        );
        camera.set_playback_rate(editor_media_rate(&camera));
    } else {
        camera
            .set_playback_rate(editor_media_rate(&camera) * (1.0 + drift * 0.12).clamp(0.98, 1.02));
    }
    if camera.paused() && !camera.ended() {
        let _ = camera.play();
    }
}

pub(crate) fn seek_editor_media_to_timeline(timeline_seconds: f64, playing: bool) {
    let playing = playing && !editor_replay_pending();
    sync_editor_audio_tail(timeline_seconds);
    if let Some(media) = editor_preview_media() {
        let timeline_start = editor_media_number(&media, "data-timeline-start");
        let timeline_end = editor_media_number(&media, "data-timeline-end");
        if timeline_seconds >= timeline_start && timeline_seconds <= timeline_end {
            let source_start = editor_media_number(&media, "data-source-start");
            let target =
                source_start + (timeline_seconds - timeline_start) * editor_media_rate(&media);
            if (media.current_time() - target).abs() > 0.001 {
                media.set_current_time(target);
            }
            media.set_playback_rate(editor_media_rate(&media));
        }
    }
    if let Some(camera) = editor_preview_camera() {
        let camera_start = editor_media_number(&camera, "data-timeline-start");
        let camera_end = editor_media_number(&camera, "data-timeline-end");
        if timeline_seconds >= camera_start && timeline_seconds <= camera_end {
            let source_start = editor_media_number(&camera, "data-source-start");
            camera.set_current_time(
                source_start + (timeline_seconds - camera_start) * editor_media_rate(&camera),
            );
            camera.set_playback_rate(editor_media_rate(&camera));
            if playing && camera.paused() && !camera.ended() {
                let _ = camera.play();
            }
        } else {
            let _ = camera.pause();
        }
    }
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        sync_editor_preview_audio(timeline_seconds, playing, true);
        return;
    };
    if let Ok(elements) = document.query_selector_all("video.editor-preview-overlay-media") {
        for index in 0..elements.length() {
            let Some(media) = elements
                .item(index)
                .and_then(|node| node.dyn_into::<web_sys::HtmlMediaElement>().ok())
            else {
                continue;
            };
            let start = editor_media_number(&media, "data-timeline-start");
            let end = editor_media_number(&media, "data-timeline-end");
            if timeline_seconds >= start && timeline_seconds < end {
                media.set_current_time(
                    editor_media_number(&media, "data-source-start")
                        + (timeline_seconds - start) * editor_media_rate(&media),
                );
                media.set_playback_rate(editor_media_rate(&media));
                if playing {
                    let _ = media.play();
                } else {
                    let _ = media.pause();
                }
            } else {
                let _ = media.pause();
            }
        }
    }
    sync_editor_preview_audio(timeline_seconds, playing, true);
}
