use super::*;

#[derive(Debug, PartialEq)]
enum Action {
    Wait,
    Seek(f64),
    Prime,
    Promote,
}

struct Incoming<'a> {
    phase: &'a str,
    start: f64,
    duration: f64,
    source_start: f64,
    rate: f64,
    current: f64,
    ready: u16,
    seeking: bool,
}

/// One stable seek per assignment, never chase the advancing transport while
/// decoding. Priming occurs ahead of the cut with the incoming decoder paused.
fn action(time: f64, incoming: &Incoming<'_>) -> Action {
    if !time.is_finite()
        || !incoming.start.is_finite()
        || incoming.duration <= 0.0
        || !incoming.duration.is_finite()
        || !incoming.rate.is_finite()
        || incoming.rate <= 0.0
        || !incoming.source_start.is_finite()
        || !incoming.current.is_finite()
        || time < incoming.start - 0.75
        || incoming.seeking
        || incoming.ready < 1
    {
        return Action::Wait;
    }
    match incoming.phase {
        "positioning" => {
            if incoming.ready >= 2 {
                Action::Prime
            } else {
                Action::Wait
            }
        }
        "priming" => Action::Wait,
        "prepared" => {
            if time >= incoming.start && incoming.ready >= 2 {
                Action::Promote
            } else {
                Action::Wait
            }
        }
        _ => {
            let offset = (time - incoming.start).clamp(0.0, (incoming.duration - 0.001).max(0.0));
            let target = incoming.source_start + offset * incoming.rate;
            if (incoming.current - target).abs() > 0.035 {
                Action::Seek(target)
            } else if incoming.ready >= 2 {
                Action::Prime
            } else {
                Action::Wait
            }
        }
    }
}

fn prime_decoded_frame(media: &web_sys::HtmlMediaElement) -> bool {
    // Warm the decoded frame without exposing a future clip through outgoing
    // crops/transparency, and without starting its source clock early.
    let Some(video) = media.dyn_ref::<web_sys::HtmlVideoElement>() else {
        return false;
    };
    if video.video_width() == 0 || video.video_height() == 0 {
        return false;
    }
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return false;
    };
    let Ok(element) = document.create_element("canvas") else {
        return false;
    };
    let Ok(canvas) = element.dyn_into::<web_sys::HtmlCanvasElement>() else {
        return false;
    };
    canvas.set_width(2);
    canvas.set_height(2);
    let Ok(Some(context)) = canvas.get_context("2d") else {
        return false;
    };
    let Ok(context) = context.dyn_into::<web_sys::CanvasRenderingContext2d>() else {
        return false;
    };
    context
        .draw_image_with_html_video_element_and_dw_and_dh(video, 0.0, 0.0, 2.0, 2.0)
        .is_ok()
}

fn preparation_current(
    connected: bool,
    replaying: bool,
    active: bool,
    key: Option<&str>,
    expected: &str,
    phase: Option<&str>,
) -> bool {
    connected && !replaying && !active && key == Some(expected) && phase == Some("priming")
}

pub(super) fn decoder_caught_up(source_time: f64, live_time: f64) -> bool {
    source_time.is_finite() && live_time.is_finite() && source_time >= live_time - 0.08
}

pub(crate) fn advance_editor_visual_boundary(
    timeline_seconds: f64,
    mut active_video_slot: Signal<bool>,
) -> Option<f64> {
    if editor_replay_pending() {
        return None;
    }
    let media = editor_preview_media()?;
    let next = editor_preview_next_media()?;
    let start = editor_media_number(&next, "data-timeline-start");
    let duration = editor_media_number(&next, "data-duration");
    let source_start = editor_media_number(&next, "data-source-start");
    let rate = editor_media_rate(&next);
    let key = format!(
        "{:?}:{:?}:{start}:{duration}:{source_start}:{rate}",
        next.get_attribute("src"),
        next.get_attribute("data-clip-id")
    );
    if next.get_attribute("data-handoff-key").as_deref() != Some(&key) {
        let _ = next.set_attribute("data-handoff-key", &key);
        let _ = next.remove_attribute("data-handoff");
        let _ = next.pause();
    }
    let phase = next.get_attribute("data-handoff").unwrap_or_default();
    match action(
        timeline_seconds,
        &Incoming {
            phase: &phase,
            start,
            duration,
            source_start,
            rate,
            current: next.current_time(),
            ready: next.ready_state(),
            seeking: next.seeking(),
        },
    ) {
        Action::Wait => {}
        Action::Seek(target) => {
            let _ = next.set_attribute("data-handoff", "positioning");
            let _ = next.set_attribute("data-ready", "false");
            next.set_current_time(target);
        }
        Action::Prime => {
            // Decode/upload before the boundary; no presentation of the future
            // clip and no source-time advance while the outgoing clip plays.
            if !prime_decoded_frame(&next) {
                return None;
            }
            let _ = next.set_attribute("data-handoff", "priming");
            spawn(async move {
                next_animation_frame().await;
                if preparation_current(
                    next.is_connected(),
                    editor_replay_pending(),
                    next.get_attribute("data-editor-video-active").as_deref() != Some("false"),
                    next.get_attribute("data-handoff-key").as_deref(),
                    &key,
                    next.get_attribute("data-handoff").as_deref(),
                ) {
                    let _ = next.set_attribute("data-handoff", "prepared");
                }
            });
        }
        Action::Promote => {
            if timeline_seconds < editor_media_number(&media, "data-timeline-end") {
                return None;
            }
            // Ready handoffs need no outgoing freeze canvas or extra wait. Any
            // residual decoder drift is handled by normal live video sync.
            let _ = next.set_attribute("class", "editor-preview-media");
            let _ = media.set_attribute(
                "class",
                "editor-preview-media editor-preview-media-buffered",
            );
            let _ = media.set_attribute("data-editor-video-active", "false");
            let _ = next.set_attribute("data-editor-video-active", "true");
            let _ = next.remove_attribute("data-handoff");
            if !decoder_caught_up(editor_media_timeline_seconds(&next), timeline_seconds) {
                // A slow first decode must not rewind the transport when this
                // video becomes its clock source. Let the RAF clock advance
                // until ordinary drift correction brings the decoder in sync.
                let _ = next.set_attribute("data-handoff-catching-up", "true");
            }
            let _ = media.pause();
            next.set_playback_rate(rate);
            if next.paused()&&!editor_timeline_holding() {
                let _ = next.play();
            }
            active_video_slot.set(!active_video_slot());
            return Some(timeline_seconds);
        }
    }
    if timeline_seconds >= editor_media_number(&media, "data-timeline-end") {
        let _ = media.pause();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn incoming(phase: &str) -> Incoming<'_> {
        Incoming {
            phase,
            start: 4.0,
            duration: 2.0,
            source_start: 8.0,
            rate: 1.0,
            current: 8.0,
            ready: 4,
            seeking: false,
        }
    }
    #[test]
    fn prepare_before_cut_then_promote_without_seeking_or_starting_early() {
        assert_eq!(action(3.0, &incoming("")), Action::Wait);
        assert_eq!(action(3.5, &incoming("")), Action::Prime);
        assert_eq!(action(3.9, &incoming("prepared")), Action::Wait);
        assert_eq!(action(4.0, &incoming("prepared")), Action::Promote);
        assert_eq!(action(4.08, &incoming("prepared")), Action::Promote);
    }
    #[test]
    fn slow_decoder_never_chases_an_advancing_seek_target() {
        let mut next = incoming("");
        next.current = 0.0;
        assert_eq!(action(4.0, &next), Action::Seek(8.0));
        next.phase = "positioning";
        next.seeking = true;
        for time in [4.01, 4.1, 4.3, 4.8] {
            assert_eq!(action(time, &next), Action::Wait);
        }
        next.seeking = false;
        next.current = 8.0;
        assert_eq!(action(4.8, &next), Action::Prime);
        next.phase = "prepared";
        assert_eq!(action(4.82, &next), Action::Promote);
    }
    #[test]
    fn gaps_speed_and_late_entry_keep_readiness_and_source_bounds() {
        let mut next = incoming("");
        next.start = 5.0;
        next.rate = 3.0;
        assert_eq!(action(4.0, &next), Action::Wait);
        assert_eq!(action(4.5, &next), Action::Prime);
        next.current = 0.0;
        let Action::Seek(target) = action(5.1, &next) else {
            panic!("late entry should seek once");
        };
        assert!((target - 8.3).abs() < 0.000_001);
        next.ready = 0;
        assert_eq!(action(5.1, &next), Action::Wait);
        next.ready = 1;
        next.phase = "positioning";
        assert_eq!(action(5.1, &next), Action::Wait);
        next.ready = 2;
        assert_eq!(action(5.1, &next), Action::Prime);
        next.phase = "priming";
        assert_eq!(action(5.1, &next), Action::Wait);
    }
    #[test]
    fn stale_preparation_cannot_publish_after_seek_reassignment_replay_or_unmount() {
        assert!(preparation_current(
            true,
            false,
            false,
            Some("clip-b"),
            "clip-b",
            Some("priming")
        ));
        assert!(!preparation_current(
            false,
            false,
            false,
            Some("clip-b"),
            "clip-b",
            Some("priming")
        ));
        assert!(!preparation_current(
            true,
            true,
            false,
            Some("clip-b"),
            "clip-b",
            Some("priming")
        ));
        assert!(!preparation_current(
            true,
            false,
            true,
            Some("clip-b"),
            "clip-b",
            Some("priming")
        ));
        assert!(!preparation_current(
            true,
            false,
            false,
            Some("clip-c"),
            "clip-b",
            Some("priming")
        ));
        assert!(!preparation_current(
            true,
            false,
            false,
            Some("clip-b"),
            "clip-b",
            None
        ));
    }
    #[test]
    fn late_decoder_cannot_rewind_the_transport_after_promotion() {
        assert!(!decoder_caught_up(4.0, 4.82));
        assert!(!decoder_caught_up(4.8, 5.1));
        assert!(decoder_caught_up(5.08, 5.1));
        assert!(decoder_caught_up(5.12, 5.1));
        assert!(!decoder_caught_up(f64::NAN, 5.1));
    }
}
