use super::*;

fn preview_root() -> Option<web_sys::Element> {
    web_sys::window()?.document()?.get_element_by_id("editor-video-preview")
}

/// The latest explicit seek owns the clock until a decoder reaches it. This
/// lives on the preview owner, not a slot which can be reassigned mid-seek.
pub(crate) fn begin_editor_seek(target: f64) {
    if let Some(root) = preview_root() {
        let _ = root.set_attribute("data-seek-pending", "true");
        let duration = root.get_attribute("data-project-duration")
            .and_then(|value| value.parse().ok()).unwrap_or(target);
        sync_editor_playback_readouts(target, duration);
    }
}

pub(crate) fn editor_seek_pending() -> bool {
    preview_root().is_some_and(|root| root.has_attribute("data-seek-pending"))
}

fn clock_ready(seeking: bool, ready: u16, start: f64, end: f64, time: f64, live: f64) -> bool {
    // Match the audio synchronizer's normal drift budget. A tighter gate could
    // never release a healthy audio clock which is intentionally not re-seeked.
    !seeking && ready >= 2 && live >= start && live < end
        && time.is_finite() && live.is_finite() && (time - live).abs() <= 0.2
}

pub(crate) fn editor_seek_clock_ready(media: &web_sys::HtmlMediaElement) -> bool {
    if media.seeking() || media.ready_state() < 2 { return false; }
    if !editor_seek_pending() { return true; }
    let Some(live) = editor_preview_live_timeline() else { return false; };
    if !clock_ready(media.seeking(), media.ready_state(),
        editor_media_number(media, "data-timeline-start"),
        editor_media_number(media, "data-timeline-end"),
        editor_media_timeline_seconds(media), live) { return false; }
    if let Some(root) = preview_root() {
        let _ = root.remove_attribute("data-seek-pending");
    }
    true
}

/// Decoder/event clocks may lag, but continuous playback must never rewind.
/// Explicit seeks reset the reference before this is applied.
pub(crate) fn forward_playback_time(clock: f64, reference: f64) -> f64 {
    if clock.is_finite() { clock.max(reference) } else { reference }
}

/// A late or stalled decoder must not freeze the transport while catching up.
/// Keep advancing by real frame time, including during a ready-slot handoff.
pub(crate) fn advance_playback_clock(clock: Option<f64>, reference: f64, elapsed: f64) -> f64 {
    forward_playback_time(clock.unwrap_or(reference), reference + elapsed.clamp(0.0, 0.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backward_seek_rejects_old_slot_and_pending_decoder() {
        assert!(!clock_ready(false, 4, 5.0, 10.0, 5.4, 4.7));
        assert!(!clock_ready(true, 4, 0.0, 5.0, 4.7, 4.7));
        assert!(!clock_ready(false, 1, 0.0, 5.0, 4.7, 4.7));
        assert!(!clock_ready(false, 4, 0.0, 5.0, 4.0, 4.7));
        assert!(clock_ready(false, 4, 0.0, 5.0, 4.72, 4.7));
        assert!(clock_ready(false, 4, 0.0, 5.0, 4.55, 4.7),
            "Healthy audio drift within its normal budget must not strand the gate");
    }

    #[test]
    fn latest_seek_and_live_clock_supersede_earlier_completions() {
        assert!(!clock_ready(false, 4, 0.0, 10.0, 4.7, 2.0));
        assert!(clock_ready(false, 4, 0.0, 10.0, 2.02, 2.0));
        // A slow decoder follows the advancing RAF clock, not an obsolete target.
        assert!(!clock_ready(false, 4, 0.0, 10.0, 2.0, 2.5));
        assert!(clock_ready(false, 4, 0.0, 10.0, 2.49, 2.5));
    }

    #[test]
    fn settling_clock_cannot_replay_transition_progress() {
        let mut live = 4.7;
        for time in [4.71, 4.73, 4.70, 4.78, 4.75, 4.81] {
            let next = forward_playback_time(time, live);
            assert!(next >= live);
            live = next;
        }
        assert_eq!(forward_playback_time(2.01, 2.0), 2.01,
            "An explicit backward seek supplies a new reference");
        assert_eq!(forward_playback_time(f64::NAN, 2.0), 2.0);
    }

    #[test]
    fn late_handoff_decoder_does_not_pause_transition_progress() {
        let mut live = 5.0;
        for frame in 0..60 {
            let late_decoder = 4.85 + frame as f64 / 60.0;
            let next = advance_playback_clock(Some(late_decoder), live, 1.0 / 60.0);
            assert!((next - live - 1.0 / 60.0).abs() < 0.000_001);
            live = next;
        }
        assert!((live - 6.0).abs() < 0.000_001);
    }

    #[test]
    fn repeated_decoder_samples_and_unavailable_clock_keep_moving() {
        let mut live = 4.7;
        for clock in [Some(4.7), Some(4.7), None, Some(4.71), Some(f64::NAN)] {
            let next = advance_playback_clock(clock, live, 0.016);
            assert!(next > live, "No plateau when decoded time is unchanged or behind");
            live = next;
        }
        assert_eq!(advance_playback_clock(Some(2.01), 2.0, 0.016), 2.016,
            "Explicit backward seeks still start from the new reference");
        assert_eq!(advance_playback_clock(Some(2.04), 2.0, 0.016), 2.04,
            "An advancing master clock remains usable");
    }

    #[test]
    fn repeated_backward_seeks_cross_the_effect_once_per_requested_pass() {
        for _ in 0..20 {
            let mut live = 4.5;
            let mut pending = true;
            let mut previous_progress = 0.0_f64;
            let mut completions = 0;
            for step in 0..100 {
                // The old slot can still report a position past the cut, and
                // a delayed decoder can return earlier samples after catch-up.
                let sample = if step < 4 { 5.8 } else { live - 0.02 };
                if pending && clock_ready(step < 3, 4, 0.0, 10.0, sample, live) {
                    pending = false;
                }
                live = if pending { live + 0.016 }
                    else { forward_playback_time(sample, live + 0.016) };
                let progress = ((live - 4.6) / 0.8).clamp(0.0, 1.0);
                assert!(progress >= previous_progress);
                if progress == 1.0 && previous_progress < 1.0 { completions += 1; }
                previous_progress = progress;
            }
            assert!(!pending);
            assert_eq!(completions, 1);
        }
    }
}
