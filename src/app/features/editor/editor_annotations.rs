use super::*;
use wasm_bindgen_futures::JsFuture;

#[component]
pub(super) fn EditorAnnotations(
    source: String,
    timeline_start_ticks: u64,
    timeline_end_ticks: u64,
    source_start_ticks: u64,
    source_duration_ticks: u64,
    ticks_per_second: u32,
    playing: Signal<bool>,
    playhead_seconds: Signal<f64>,
    visual_style: String,
    override_document: Option<AnnotationDocument>,
    mut error: Signal<String>,
) -> Element {
    let mut document = use_signal(|| None::<AnnotationDocument>);
    let mut visible_strokes = use_signal(Vec::<AnnotationStroke>::new);
    let mut visible_snapshot = use_signal(|| None::<usize>);
    let mut visible_view_box = use_signal(kelios_project::AnnotationViewBox::default);
    let mut viewport_short_side = use_signal(|| 1.0f64);
    let mut edited_document=use_signal(||override_document.clone());
    // use_future owns a long-lived loop. Keep mutable clip timing in a signal
    // rather than letting that loop retain the mount-time (often 1×) values.
    let mut timing=use_signal(||(timeline_start_ticks,timeline_end_ticks,source_start_ticks,source_duration_ticks,ticks_per_second));
    use_effect(use_reactive!(|(timeline_start_ticks,timeline_end_ticks,source_start_ticks,source_duration_ticks,ticks_per_second,)| {
        timing.set((timeline_start_ticks,timeline_end_ticks,source_start_ticks,source_duration_ticks,ticks_per_second));
    }));
    use_effect(use_reactive!(|(override_document,)| {
        edited_document.set(override_document);
        visible_snapshot.set(None);
        visible_strokes.set(Vec::new());
    }));
    let source_for_load = source.clone();
    use_future(move || {
        let source = source_for_load.clone();
        async move {
            let Some(window) = web_sys::window() else {
                return;
            };
            let Ok(response) = JsFuture::from(window.fetch_with_str(&source)).await else {
                error.set("Could not load drawings for the preview. Reopen the project; the original drawing file is unchanged.".into());
                return;
            };
            let Ok(response) = response.dyn_into::<web_sys::Response>() else {
                return;
            };
            if !response.ok() {
                error.set("The preview drawing file is missing or inaccessible. The original recording is unchanged.".into());
                return;
            }
            let Ok(promise) = response.json() else {
                error.set("The preview drawing file could not be read.".into());
                return;
            };
            let Ok(value) = JsFuture::from(promise).await else {
                error.set("The preview drawing file contains invalid data.".into());
                return;
            };
            if let Ok(loaded) = serde_wasm_bindgen::from_value::<AnnotationDocument>(value) {
                document.set(Some(loaded));
            } else {
                error.set("The preview drawing file uses an unsupported format.".into());
            }
        }
    });
    use_future(move || async move {
        loop {
            if let Some(short_side) = annotation_viewport_short_side()
                && (viewport_short_side() - short_side).abs() > 0.5
            {
                viewport_short_side.set(short_side);
            }
            let timeline_seconds = if playing() {
                next_animation_frame().await;
                editor_playback_timeline_seconds().unwrap_or_else(&*playhead_seconds)
            } else {
                sleep_ms(32).await;
                playhead_seconds()
            };
            let (start,end,source_start,source_duration,timebase)=*timing.peek();
            let timeline_ticks =
                (timeline_seconds.max(0.0) * f64::from(timebase.max(1))).round() as u64;
            let active_ticks = kelios_project::annotation_source_ticks(timeline_ticks,start,end,source_start,source_duration);
            let next = active_ticks.and_then(|ticks| {
                let edited=edited_document.read();
                let original=document.read();
                edited.as_ref().or(original.as_ref())?
                    .snapshots
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|(_, snapshot)| snapshot.at_ticks <= ticks)
                    .map(|(index, snapshot)| (index, snapshot.strokes.clone(), snapshot.view_box))
            });
            let next_index = next.as_ref().map(|(index, _, _)| *index);
            if visible_snapshot() != next_index {
                visible_snapshot.set(next_index);
                let (strokes, view_box) = next
                    .map(|(_, strokes, view_box)| (strokes, view_box))
                    .unwrap_or_else(|| (Vec::new(), kelios_project::AnnotationViewBox::default()));
                visible_strokes.set(strokes);
                visible_view_box.set(view_box);
            }
        }
    });
    let view_box = visible_view_box();
    let view_box_value = format!(
        "{} {} {} {}",
        view_box.x, view_box.y, view_box.width, view_box.height
    );
    let crop_scale =
        f64::from(kelios_project::ANNOTATION_COORDINATE_MAX) / f64::from(view_box.width.max(1));
    let stroke_pixel_scale = viewport_short_side() / 1_000.0 * crop_scale;
    rsx! {
        div {
            class: "editor-annotation-transform",
            style: "{visual_style}",
            svg {
                id: "editor-annotation-layer",
                class: "editor-annotation-layer",
                view_box: "{view_box_value}",
                preserve_aspect_ratio: "none",
                for stroke in visible_strokes.read().iter() {
                    path {
                        key: "{stroke.id}",
                        d: "{annotation_overlay::stroke_path(stroke)}",
                        fill: "none",
                        stroke: "{annotation_overlay::css_color(stroke.color)}",
                        stroke_width: "{editor_stroke_width(stroke, stroke_pixel_scale)}",
                        vector_effect: "non-scaling-stroke",
                        stroke_linecap: "round",
                        stroke_linejoin: "round"
                    }
                }
            }
        }
    }
}

fn annotation_viewport_short_side() -> Option<f64> {
    let layer = web_sys::window()?
        .document()?
        .get_element_by_id("editor-annotation-layer")?;
    let bounds = layer.get_bounding_client_rect();
    Some(bounds.width().min(bounds.height()).max(1.0))
}

fn editor_stroke_width(stroke: &AnnotationStroke, pixel_scale: f64) -> f64 {
    f64::from(stroke.width_milli) * pixel_scale
}
