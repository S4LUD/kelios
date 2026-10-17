use super::*;

pub(crate) fn editor_preview_master_audio() -> Option<web_sys::HtmlMediaElement> {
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

pub(crate) fn editor_audio_timeline_seconds(audio: &web_sys::HtmlMediaElement) -> f64 {
    let timeline_start = editor_media_number(audio, "data-timeline-start");
    let timeline_end = editor_media_number(audio, "data-timeline-end");
    let source_start = editor_media_number(audio, "data-source-start");
    (timeline_start + (audio.current_time() - source_start).max(0.0) / editor_media_rate(audio))
        .clamp(timeline_start, timeline_end)
}

pub(crate) fn sync_editor_preview_audio(timeline_seconds: f64, playing: bool, force_seek: bool) {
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
        let base_volume = number("data-volume").clamp(0.0, 4.0);
        let local_time = (timeline_seconds - timeline_start).max(0.0);
        let remaining = (timeline_end - timeline_seconds).max(0.0);
        let fade_in = number("data-fade-in");
        let fade_out = number("data-fade-out");
        let fade_gain = if fade_in > 0.0 && local_time < fade_in {
            local_time / fade_in
        } else if fade_out > 0.0 && remaining < fade_out {
            remaining / fade_out
        } else {
            1.0
        };
        let volume = (base_volume * fade_gain).clamp(0.0, 4.0);
        let muted = audio
            .get_attribute("data-muted")
            .is_some_and(|value| value == "true");
        editor_audio_playback::set_editor_audio_gain(
            &audio,
            if muted { 0.0 } else { volume },
            playing,
        );
        audio.set_muted(muted);
        let active = timeline_seconds >= timeline_start && timeline_seconds < timeline_end;
        let was_active = audio.get_attribute("data-active").as_deref() == Some("true");
        let _ = audio.set_attribute("data-active", if active { "true" } else { "false" });
        if !active {
            audio.set_playback_rate(1.0);
            let _ = audio.pause();
            continue;
        }
        let rate = (number("data-source-duration")
            / (timeline_end - timeline_start).max(0.000_001))
        .max(0.001);
        let desired_time = number("data-source-start") + (timeline_seconds - timeline_start) * rate;
        if should_seek_preview_audio(
            force_seek,
            was_active,
            audio.seeking(),
            audio.current_time(),
            desired_time,
        ) {
            audio.set_current_time(desired_time.max(0.0));
        }
        audio.set_playback_rate(rate);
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

pub(super) fn should_seek_preview_audio(
    force_seek: bool,
    was_active: bool,
    seeking: bool,
    current_time: f64,
    desired_time: f64,
) -> bool {
    // Re-entering a clip must rewind an ended element and account for any
    // frame overshoot. During continuous playback, leave synchronized media
    // alone; repeatedly seeking would prevent decoding and audible playback.
    force_seek || !was_active || (!seeking && (current_time - desired_time).abs() > 0.2)
}
