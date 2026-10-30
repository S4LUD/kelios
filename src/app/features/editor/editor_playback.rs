use super::*;
use super::editor_timeline_support::current_timeline_time_map;

#[path = "playback/audio_sync.rs"]
mod audio_sync;
#[path = "playback/layout.rs"]
mod layout;
#[path = "playback/recording_overlays.rs"]
mod recording_overlays;
#[path = "playback/replay.rs"]
mod replay;
#[path = "playback/video_sync.rs"]
mod video_sync;
#[path = "playback/handoff.rs"]
mod handoff;
#[path = "playback/seek_guard.rs"]
mod seek_guard;
#[path = "playback/pauses.rs"]
mod pauses;
pub(super) use pauses::{editor_has_timeline_pauses,editor_timeline_holding,begin_pause_at_position,request_pause_seek,pause_seek_serial,pause_media,release_pause_frame,publish_pause_clock,pause_readout_times,PausePreviewClock};
pub(super) use seek_guard::{advance_playback_clock, begin_editor_seek, editor_seek_pending, forward_playback_time};

pub(super) use audio_sync::{
    editor_audio_timeline_seconds, editor_preview_master_audio, sync_editor_preview_audio,
    refresh_editor_preview_audio_mix,
};
pub(super) use layout::{
    animate_editor_layout_transition, capture_editor_layout_transition,
    position_editor_assistant_panel, position_editor_camera_overlay,
};
pub(super) use recording_overlays::{
    POINTER_ARROW_ASSET, apply_editor_auto_zoom, apply_editor_caption_overlay,
    apply_editor_pointer_overlay,
};
pub(super) use replay::{
    EditorPlaybackFeedback, editor_replay_pending,
    release_editor_preview_frame,
};
pub(super) use video_sync::{
    seek_editor_media_to_timeline, sync_editor_audio_tail,
    sync_editor_preview_camera, sync_editor_preview_video,
};
pub(super) use handoff::advance_editor_visual_boundary;

#[cfg(test)]
use audio_sync::should_seek_preview_audio;
#[cfg(test)]
use layout::fitted_preview_canvas;
#[cfg(test)]
use replay::replay_frame_ready;
use replay::{preview_replay_requested, restart_editor_preview};

/// Only native-generated PNG data URIs are used for proposal-only assets.
/// Ordinary recording/media paths retain the existing file protocol resolver.
pub(super) fn editor_asset_source(path: &str) -> String {
    if path.starts_with("data:image/png;base64,") {
        path.to_owned()
    } else {
        convert_file_src(path)
    }
}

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

#[cfg(test)]
mod preview_geometry_tests {
    use super::fitted_preview_canvas;

    #[test]
    fn canvas_fills_remaining_workspace_without_overflow_or_distortion() {
        // Open/closed dock, normal/minimized timeline, and compact window.
        for (width, height) in [(1468.0, 858.0), (1828.0, 858.0), (1468.0, 626.0), (680.0, 300.0)] {
            for aspect in [16.0 / 9.0, 1.0, 9.0 / 16.0] {
                let (w, h) = fitted_preview_canvas(width, height, aspect);
                assert!(w <= width + 0.001 && h <= height + 0.001);
                assert!((w / h - aspect).abs() < 0.000001);
                assert!((w - width).abs() < 0.001 || (h - height).abs() < 0.001);
            }
        }
        let (w, _) = fitted_preview_canvas(1468.0, 858.0, 16.0 / 9.0);
        assert_eq!(w, 1468.0, "Open dock must not leave the obsolete 57vw width cap");
    }
}

pub(super) fn editor_playback_timeline_seconds() -> Option<f64> {
    if let Some(audio) = editor_preview_master_audio()
        .filter(|audio| editor_seek_pending() || (!audio.ended() && !audio.paused()
            && editor_audio_timeline_seconds(audio)<editor_media_number(audio,"data-timeline-end")))
    {
        // Do not release a pending seek using video while the selected audio
        // master is still stale; it would reclaim the clock on the next frame.
        return (!audio.ended() && !audio.paused() && seek_guard::editor_seek_clock_ready(&audio))
            .then(|| editor_audio_timeline_seconds(&audio));
    }
    editor_preview_media()
        .filter(|media| {
            !media.ended()
                && !media.paused()
                && editor_media_timeline_seconds(media) < editor_media_number(media, "data-timeline-end")
        })
        .filter(|media| {
            if !media.has_attribute("data-handoff-catching-up") { return true; }
            let live=editor_preview_live_timeline().unwrap_or(0.0);
            if handoff::decoder_caught_up(editor_media_timeline_seconds(media),live) {
                let _=media.remove_attribute("data-handoff-catching-up");true
            } else { false }
        })
        .filter(seek_guard::editor_seek_clock_ready)
        .map(|media| editor_media_timeline_seconds(&media))
}

pub(super) fn editor_preview_live_timeline()->Option<f64> {
    web_sys::window()?.document()?.get_element_by_id("editor-video-preview")?
        .get_attribute("data-effect-time")?.parse::<f64>().ok().filter(|time|time.is_finite())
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
    (timeline_start + (media.current_time() - source_start).max(0.0) / editor_media_rate(media))
        .clamp(timeline_start, timeline_end)
}

fn editor_media_rate(media: &web_sys::HtmlMediaElement) -> f64 {
    let source_duration = editor_media_number(media, "data-source-duration");
    let duration = editor_media_number(media, "data-duration");
    if source_duration > 0.0 && duration > 0.0 {
        source_duration / duration
    } else {
        1.0
    }
}

#[cfg(test)]
mod audio_scheduling_tests {
    use super::{should_seek_preview_audio,preview_replay_requested,replay_frame_ready};

    #[test]
    fn replay_uses_the_end_positioned_playhead_when_decoder_clock_stops_short() {
        assert!(preview_replay_requested(6.480,6.400,6.480));
        assert!(preview_replay_requested(6.480,6.480,6.400));
        assert!(!preview_replay_requested(6.480,3.0,3.0));
        assert!(!preview_replay_requested(0.0,0.0,0.0));
        assert!(!preview_replay_requested(f64::NAN,6.0,6.0));
    }

    #[test]
    fn replay_requires_the_correct_decoded_clip_at_its_retained_start() {
        assert!(replay_frame_ready("first","first",2,false,false,12.3,12.3));
        assert!(!replay_frame_ready("first","last",4,false,false,12.3,12.3));
        assert!(!replay_frame_ready("first","first",1,false,false,12.3,12.3));
        assert!(!replay_frame_ready("first","first",4,true,false,12.3,12.3));
        assert!(!replay_frame_ready("first","first",4,false,true,12.3,12.3));
        assert!(!replay_frame_ready("first","first",4,false,false,0.0,12.3));
        assert!(!replay_frame_ready("first","first",4,false,false,f64::NAN,12.3));
    }

    #[test]
    fn entering_a_later_clip_aligns_to_the_live_clock() {
        assert!(should_seek_preview_audio(false, false, false, 0.0, 0.08));
    }

    #[test]
    fn replay_rewinds_an_ended_clip() {
        assert!(should_seek_preview_audio(false, false, false, 3.52, 0.0));
    }

    #[test]
    fn explicit_seeks_apply_even_with_a_pending_seek() {
        assert!(should_seek_preview_audio(true, true, true, 1.0, 2.0));
    }

    #[test]
    fn continuous_playback_does_not_seek_every_frame() {
        assert!(!should_seek_preview_audio(false, true, false, 1.0, 1.03));
        assert!(!should_seek_preview_audio(false, true, true, 1.0, 1.5));
    }

    #[test]
    fn late_or_stalled_audio_is_realigned() {
        assert!(should_seek_preview_audio(false, true, false, 1.0, 1.5));
    }
}

pub(super) fn toggle_editor_preview(mut playing: Signal<bool>, mut playhead_seconds: Signal<f64>) {
    if editor_timeline_holding() {
        playing.set(!playing());pause_media();return;
    }
    if playing() {
        let media = editor_preview_media();
        let timeline_seconds = if editor_replay_pending() || editor_has_timeline_pauses() {
            playhead_seconds()
        } else {
            editor_playback_timeline_seconds().unwrap_or_else(&*playhead_seconds)
        };
        if let Some(root) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("editor-video-preview"))
        {
            let _ = root.remove_attribute("data-replay-pending");
        }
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
        seek_editor_media_to_timeline(timeline_seconds, false);
        return;
    }

    if begin_pause_at_position(playhead_seconds()) {playing.set(true);return;}
    let Some(media) = editor_preview_media() else {
        let duration = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("editor-video-preview"))
            .and_then(|element| element.get_attribute("data-project-duration"))
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or(0.0);
        if duration <= 0.0 {
            return;
        }
        let target = if duration > 0.0 && playhead_seconds() >= duration - 0.001 {
            0.0
        } else {
            playhead_seconds()
        };
        playhead_seconds.set(target);
        playing.set(true);
        if !begin_pause_at_position(target){sync_editor_preview_audio(target, true, true);}
        return;
    };
    let timeline_seconds = if editor_has_timeline_pauses(){playhead_seconds()}else{editor_playback_timeline_seconds().unwrap_or(playhead_seconds())};
    let project_duration = editor_media_number(&media, "data-project-duration");
    if preview_replay_requested(project_duration, timeline_seconds, playhead_seconds()) {
        restart_editor_preview(playing, playhead_seconds);
        return;
    }
    playing.set(true);
    sync_editor_preview_audio(timeline_seconds, true, true);
    if let Some(camera) = editor_preview_camera() {
        let _ = camera.set_attribute("data-playback-enabled", "true");
    }
    sync_editor_preview_camera(timeline_seconds);
    if timeline_seconds < editor_media_number(&media, "data-timeline-end") {
        let _ = media.play();
    }
}

pub(super) fn seek_editor_preview(
    seconds: f64,
    duration_seconds: f64,
    mut playhead_seconds: Signal<f64>,
    playing: Signal<bool>,
) {
    let target = (playhead_seconds() + seconds).clamp(0.0, duration_seconds);
    request_pause_seek();
    playhead_seconds.set(target);
    seek_editor_media_to_timeline(target, playing());
}

pub(super) fn sync_editor_playhead_position() -> Option<f64> {
    let duration = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("editor-video-preview"))
        .and_then(|element| element.get_attribute("data-project-duration"))
        .and_then(|value| value.parse::<f64>().ok())?;
    if duration <= 0.0 {
        return None;
    }
    let timeline_seconds = editor_playback_timeline_seconds()?;
    Some(timeline_seconds)
}

// Continuous playback is DOM-driven to avoid rebuilding a long waveform and
// timeline at video frame rate. Readouts must use that same live media clock,
// not the reactive seek position (which changes only at edit/seek boundaries).
pub(super) fn sync_editor_playback_readouts(timeline_seconds: f64, duration_seconds: f64) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let current = if timeline_seconds.is_finite() {
        timeline_seconds.clamp(0.0, duration_seconds.max(0.0))
    } else {
        0.0
    };
    if let Some(preview) = document.get_element_by_id("editor-video-preview") {
        let _ = preview.set_attribute("data-effect-time", &current.to_string());
    }
    canvas_follow::update_follow_preview(current);
    if let Some(timeline) = document
        .get_element_by_id("editor-timeline")
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let position = if duration_seconds > 0.0 {
            current_timeline_time_map().map_or_else(
                || (current * 100.0 / duration_seconds).clamp(0.0, 100.0),
                |map|map.percent_seconds(current),
            )
        } else {
            0.0
        };
        let _ = timeline
            .style()
            .set_property("--playhead-position", &format!("{position:.5}%"));
    }
    if let Ok(readouts) = document.query_selector_all("[data-editor-playback-clock=\"true\"]") {
        for index in 0..readouts.length() {
            let Some(element) = readouts
                .item(index)
                .and_then(|node| node.dyn_into::<web_sys::Element>().ok())
            else {
                continue;
            };
            let milliseconds =
                element.get_attribute("data-clock-milliseconds").as_deref() == Some("true");
            let (output_time,output_duration)=pause_readout_times(current,duration_seconds);
            let text = playback_readout_text(output_time, output_duration, milliseconds);
            // Preserve the renderer-owned text node so later pause/seek
            // renders still update the same node rather than a detached one.
            if let Some(node) = element
                .first_child()
                .filter(|node| node.node_type() == web_sys::Node::TEXT_NODE)
            {
                if node.node_value().as_deref() != Some(text.as_str()) {
                    node.set_node_value(Some(&text));
                }
            }
        }
    }
    if let Some(scrubber) = document
        .query_selector(".editor-preview-fullscreen-scrubber")
        .ok()
        .flatten()
    {
        // Paused seeking still uses normal reactive renders; only advance the
        // range property while playback owns the clock.
        let _ = js_sys::Reflect::set(
            scrubber.as_ref(),
            &JsValue::from_str("value"),
            &JsValue::from_str(&current.to_string()),
        );
        if let Some(element) = scrubber.dyn_ref::<web_sys::HtmlElement>() {
            let fill = (current / duration_seconds.max(0.001) * 100.0).clamp(0.0, 100.0);
            let _ = element.style().set_property("--settings-slider-fill", &format!("{fill}%"));
        }
    }
}

fn playback_readout_text(current: f64, duration: f64, milliseconds: bool) -> String {
    format!(
        "{} / {}",
        fmt_timeline_time(current, milliseconds),
        fmt_timeline_time(duration, milliseconds)
    )
}

#[cfg(test)]
mod playback_readout_tests {
    use super::*;
    #[test]
    fn live_media_time_formats_long_and_short_recordings() {
        assert_eq!(playback_readout_text(90.0, 3920.0, false), "01:30 / 01:05:20");
        assert_eq!(playback_readout_text(0.125, 5.924, true), "00:00.125 / 00:05.924");
        assert_ne!(playback_readout_text(2.0, 3920.0, false), playback_readout_text(0.0, 3920.0, false));
    }
}
