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
        // Muting changes audibility, never ownership of the transport clock.
        // Muted active elements continue playing and remain synchronized.
        if audio.get_attribute("data-active").as_deref() != Some("true") {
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

/// Apply an audio-only edit without seeking, pausing or restarting any media.
pub(crate) fn refresh_editor_preview_audio_mix(timeline_seconds: f64, playing: bool) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Ok(elements) = document.query_selector_all(".editor-preview-audio") else {
        return;
    };
    for index in 0..elements.length() {
        if let Some(audio) = elements
            .item(index)
            .and_then(|node| node.dyn_into::<web_sys::HtmlMediaElement>().ok())
        {
            apply_editor_audio_mix(&audio, timeline_seconds, playing);
        }
    }
}

fn apply_editor_audio_mix(audio: &web_sys::HtmlMediaElement, timeline: f64, playing: bool) {
    let holding=editor_timeline_holding();
    let playing=playing&&!holding;
    let number = |name| editor_media_number(audio, name);
    let volume = preview_audio_gain(
        number("data-volume"),
        timeline,
        number("data-timeline-start"),
        number("data-timeline-end"),
        number("data-fade-in"),
        number("data-fade-out"),
    );
    let muted = audio.get_attribute("data-muted").as_deref() == Some("true");
    editor_audio_playback::set_editor_audio_gain(audio, if muted||holding { 0.0 } else { volume }, playing);
    audio.set_muted(muted||holding);
}

fn preview_audio_gain(
    base: f64,
    timeline: f64,
    start: f64,
    end: f64,
    fade_in: f64,
    fade_out: f64,
) -> f64 {
    let local = (timeline - start).max(0.0);
    let remaining = (end - timeline).max(0.0);
    let fade = if fade_in > 0.0 && local < fade_in {
        local / fade_in
    } else if fade_out > 0.0 && remaining < fade_out {
        remaining / fade_out
    } else {
        1.0
    };
    (base.clamp(0.0, 4.0) * fade).clamp(0.0, 4.0)
}

pub(crate) fn sync_editor_preview_audio(timeline_seconds: f64, playing: bool, force_seek: bool) {
    let playing=playing&&!editor_timeline_holding();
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
        apply_editor_audio_mix(&audio, timeline_seconds, playing);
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
        audio.set_muted(editor_timeline_holding()||audio.get_attribute("data-muted").as_deref() == Some("true"));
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

#[cfg(test)]
mod mix_tests {
    use super::*;

    #[test]
    fn mix_refresh_retains_current_fades_and_above_unity_gain() {
        assert_eq!(preview_audio_gain(2.0, 5.0, 0.0, 10.0, 2.0, 2.0), 2.0);
        assert_eq!(preview_audio_gain(2.0, 1.0, 0.0, 10.0, 2.0, 2.0), 1.0);
        assert_eq!(preview_audio_gain(2.0, 9.0, 0.0, 10.0, 2.0, 2.0), 1.0);
        assert_eq!(preview_audio_gain(2.0, 10.0, 0.0, 10.0, 2.0, 2.0), 0.0);
        assert_eq!(preview_audio_gain(8.0, 5.0, 0.0, 10.0, 0.0, 0.0), 4.0);
    }
}
