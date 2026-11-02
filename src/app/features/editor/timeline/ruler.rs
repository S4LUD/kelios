use super::*;

#[derive(Clone, Copy)]
pub(super) struct RulerSignals {
    pub(super) scrubbing: Signal<bool>,
    pub(super) scrub: super::scrub::TimelineScrub,
    pub(super) magnetic_snapping: Signal<bool>,
}

pub(super) struct RulerModel {
    pub(super) time_map: std::rc::Rc<TimelineTimeMap>,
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
        scrubbing,
        scrub,
        magnetic_snapping,
    } = signals;
    let RulerModel {
        time_map,
        ticks_per_second,
        frame_rate_numerator,
        frame_rate_denominator,
        ruler_step_percent,
        ruler_ticks,
        trim_readout,
        snap_target,
    } = model;
    let seek_map = time_map.clone();
    rsx! {
    div {
        id: "editor-timeline-ruler",
        class: if scrubbing() { "timeline-ruler scrubbing" } else { "timeline-ruler" },
        style: "--timeline-ruler-step: {ruler_step_percent:.8}%;",
        onpointerdown: move |event| {
            event.prevent_default();
            event.stop_propagation();
            scrub.begin(event.data().pointer_id(), event.data().client_coordinates().x,
                seek_map.clone(), (frame_rate_numerator, frame_rate_denominator));
        },
        onpointermove: move |event| {
            if *scrubbing.peek() {
                event.prevent_default();
                scrub.queue(event.data().pointer_id(), event.data().client_coordinates().x);
            }
        },
        onpointerup: move |event| scrub.finish(
            Some(event.data().pointer_id()), Some(event.data().client_coordinates().x)),
        onpointercancel: move |event| scrub.finish(Some(event.data().pointer_id()), None),
        onlostpointercapture: move |_| scrub.finish(None, None),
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
            span {class:"timeline-snap-guide",style:format!("left:{:.8}%;",time_map.percent(target)),aria_hidden:"true"}
        }
        if let Some((start,edge,_))=trim_readout {
            span {class:"timeline-trim-guide",style:format!("left:{:.8}%;",time_map.percent(edge).clamp(0.0,100.0)),aria_hidden:"true"}
            span {class:"timeline-trim-label",style:format!("left:clamp(68px,{:.8}%,calc(100% - 68px));",time_map.percent(edge).clamp(0.0,100.0)),aria_hidden:"true",
                {format!("{} {}",if start {"Start"}else{"End"},fmt_timeline_time(edge as f64/f64::from(ticks_per_second),true))}
            }
        }
    }
    }
}
