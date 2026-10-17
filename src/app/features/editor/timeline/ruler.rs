use super::*;

#[derive(Clone, Copy)]
pub(super) struct RulerSignals {
    pub(super) scrubbing: Signal<bool>,
    pub(super) resume_after_scrub: Signal<bool>,
    pub(super) playhead_seconds: Signal<f64>,
    pub(super) playing: Signal<bool>,
    pub(super) magnetic_snapping: Signal<bool>,
}

pub(super) struct RulerModel {
    pub(super) duration: u64,
    pub(super) duration_seconds: f64,
    pub(super) ticks_per_second: u32,
    pub(super) frame_rate_numerator: u32,
    pub(super) frame_rate_denominator: u32,
    pub(super) ruler_step_percent: f64,
    pub(super) ruler_ticks: Vec<(u64, f64, String, &'static str)>,
    pub(super) trim_readout: Option<(bool, u64, u64)>,
    pub(super) snap_target: Option<u64>,
}

pub(super) fn render_timeline_ruler(signals: RulerSignals, model: RulerModel) -> Element {
    let RulerSignals {
        mut scrubbing,
        mut resume_after_scrub,
        playhead_seconds,
        playing,
        magnetic_snapping,
    } = signals;
    let RulerModel {
        duration,
        duration_seconds,
        ticks_per_second,
        frame_rate_numerator,
        frame_rate_denominator,
        ruler_step_percent,
        ruler_ticks,
        trim_readout,
        snap_target,
    } = model;
    rsx! {
    div {
        id: "editor-timeline-ruler",
        class: if scrubbing() { "timeline-ruler scrubbing" } else { "timeline-ruler" },
        style: "--timeline-ruler-step: {ruler_step_percent:.8}%;",
        onpointerdown: move |event| {
            event.prevent_default();
            let Some(fraction) = editor_timeline_pointer_fraction(
                event.data().element_coordinates().x,
            ) else {
                return;
            };
            let raw_seconds = duration_seconds * fraction;
            let snapped_seconds = snap_timeline_seconds(
                raw_seconds,
                duration_seconds,
                frame_rate_numerator,
                frame_rate_denominator,
            );
            let fraction = snapped_seconds / duration_seconds.max(f64::EPSILON);
            if let Some(media) = editor_preview_media() {
                if let Some(ruler) = editor_timeline_ruler() {
                    let _ = ruler.set_pointer_capture(event.data().pointer_id());
                }
                let should_resume = !media.paused();
                resume_after_scrub.set(should_resume);
                if should_resume {
                    let mut playing = playing;
                    playing.set(false);
                    let _ = media.pause();
                }
                scrubbing.set(true);
                seek_editor_preview_to_fraction(
                    fraction, duration_seconds, playhead_seconds, false,
                );
            }
        },
        onpointermove: move |event| {
            if scrubbing()
                && let Some(fraction) = editor_timeline_pointer_fraction(
                    event.data().element_coordinates().x,
                )
            {
                event.prevent_default();
                let raw_seconds = duration_seconds * fraction;
                let snapped_seconds = snap_timeline_seconds(
                    raw_seconds,
                    duration_seconds,
                    frame_rate_numerator,
                    frame_rate_denominator,
                );
                let fraction = snapped_seconds
                    / duration_seconds.max(f64::EPSILON);
                seek_editor_preview_to_fraction(
                    fraction, duration_seconds, playhead_seconds, false,
                );
            }
        },
        onpointerup: move |event| {
            if scrubbing()
                && let Some(fraction) = editor_timeline_pointer_fraction(
                    event.data().element_coordinates().x,
                )
            {
                let raw_seconds = duration_seconds * fraction;
                let snapped_seconds = snap_timeline_seconds(
                    raw_seconds,
                    duration_seconds,
                    frame_rate_numerator,
                    frame_rate_denominator,
                );
                let fraction = snapped_seconds / duration_seconds.max(f64::EPSILON);
                seek_editor_preview_to_fraction(
                    fraction, duration_seconds, playhead_seconds, false,
                );
            }
            finish_editor_scrub(
                scrubbing,
                resume_after_scrub,
                Some(event.data().pointer_id()),
            );
        },
        onpointercancel: move |event| finish_editor_scrub(
            scrubbing,
            resume_after_scrub,
            Some(event.data().pointer_id()),
        ),
        onlostpointercapture: move |_| finish_editor_scrub(
            scrubbing,
            resume_after_scrub,
            None,
        ),
        for (tick, left, label, tick_class) in ruler_ticks {
            span {
                class: "{tick_class}",
                key: "tick-{tick}",
                style: "left: {left:.8}%;",
                "{label}"
            }
        }
        span {
            class: "timeline-playhead-marker",
            aria_hidden: "true"
        }
        if magnetic_snapping() && let Some(target)=snap_target {
            span {class:"timeline-snap-guide",style:format!("left:{:.8}%;",target as f64*100.0/duration as f64),aria_hidden:"true"}
        }
        if let Some((start,edge,_))=trim_readout {
            span {class:"timeline-trim-guide",style:format!("left:{:.8}%;",(edge as f64*100.0/duration.max(1) as f64).clamp(0.0,100.0)),aria_hidden:"true"}
            span {class:"timeline-trim-label",style:format!("left:clamp(68px,{:.8}%,calc(100% - 68px));",(edge as f64*100.0/duration.max(1) as f64).clamp(0.0,100.0)),aria_hidden:"true",
                {format!("{} {}",if start {"Start"}else{"End"},fmt_timeline_time(edge as f64/f64::from(ticks_per_second),true))}
            }
        }
    }
    }
}
