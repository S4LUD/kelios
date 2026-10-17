use super::*;
use kelios_project::VideoAdjustments;

fn source_samples(start: u64, span: u64, ticks_per_second: u32) -> Vec<f64> {
    // Never sample the exclusive out-point (which can decode to a black frame).
    (0..6).map(|index| (start as f64 + span as f64 * index as f64 / 6.0)
        / f64::from(ticks_per_second.max(1))).collect()
}

#[component]
pub(super) fn TimelineFilmstrip(
    id: String,
    source: String,
    fallback: Option<String>,
    image: bool,
    start: u64,
    span: u64,
    ticks_per_second: u32,
    clip_filter: VideoAdjustments,
    track_filter: VideoAdjustments,
) -> Element {
    let canvas_id = format!("{id}-filmstrip");
    let target = canvas_id.clone();
    let fallback_image = fallback.clone();
    let mut evaluator = use_signal(|| None::<document::Eval>);
    use_effect(use_reactive!(|(target,source,fallback,image,start,span,ticks_per_second,clip_filter,track_filter)| {
        let current = evaluator().unwrap_or_else(|| {
            let current = document::eval(&format!("{}\n{}",
                include_str!("../../../../assets/thumbnail-colors.js"),
                include_str!("../../../../assets/timeline-thumbnails.js")));
            evaluator.set(Some(current)); current
        });
        let _ = current.send(serde_json::json!({"id":target,"source":source,"fallback":fallback,
            "image":image,"times":source_samples(start,span,ticks_per_second),
            "stages":[editor_video_adjustments::adjustment_config(clip_filter),
                editor_video_adjustments::adjustment_config(track_filter)]}));
    }));
    use_drop(move || { if let Some(current) = evaluator() {
        let _ = current.send(serde_json::json!({"stop":true}));
    }});
    rsx! { span {class:"timeline-clip-frames",
        if let Some(fallback) = fallback_image {
            for index in 0..6 { img {key:"{index}",src:fallback.clone(),alt:"",draggable:"false"} }
        }
        canvas {id:canvas_id,width:"576",height:"54",aria_hidden:"true"}
    }}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_trim_and_speed_ranges_sample_their_own_source_without_the_outpoint() {
        assert_eq!(source_samples(3_900_000,0,1_000_000),vec![3.9;6]);
        assert_eq!(source_samples(0,6_000_000,1_000_000),vec![0.,1.,2.,3.,4.,5.]);
        assert_eq!(source_samples(4_000_000,3_000_000,1_000_000),vec![4.,4.5,5.,5.5,6.,6.5]);
        assert_eq!(source_samples(4_000_000,6_000_000,1_000_000),vec![4.,5.,6.,7.,8.,9.]);
        assert!(source_samples(u64::MAX-10,10,1_000_000).iter().all(|value|value.is_finite()));
    }
}
