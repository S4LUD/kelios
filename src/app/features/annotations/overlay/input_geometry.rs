use super::*;

pub(super) fn next_drawing_enabled(
    enabled: bool,
    current: AnnotationTool,
    erasing: bool,
    chosen: AnnotationTool,
    erase: bool,
) -> bool {
    !(enabled && current == chosen && erasing == erase)
}

pub(super) fn annotation_toolbar_regions() -> Vec<[f64; 4]> {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return Vec::new();
    };
    let Ok(elements) =
        document.query_selector_all(".annotation-toolbar, .annotation-thickness-menu")
    else {
        return Vec::new();
    };
    (0..elements.length())
        .filter_map(|i| elements.item(i))
        .filter_map(|node| node.dyn_into::<web_sys::Element>().ok())
        .map(|element| {
            let rect = element.get_bounding_client_rect();
            [rect.x(), rect.y(), rect.width(), rect.height()]
        })
        .collect()
}

pub(super) fn normalized_pointer(x: f64, y: f64) -> AnnotationPoint {
    let bounds = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("annotation-canvas"))
        .map(|canvas| canvas.get_bounding_client_rect());
    let (left, top, width, height) = bounds
        .map(|bounds| {
            (
                bounds.left(),
                bounds.top(),
                bounds.width().max(1.0),
                bounds.height().max(1.0),
            )
        })
        .unwrap_or((0.0, 0.0, 1.0, 1.0));
    AnnotationPoint {
        x: ((x - left) / width * 10_000.0).round().clamp(0.0, 10_000.0) as u16,
        y: ((y - top) / height * 10_000.0).round().clamp(0.0, 10_000.0) as u16,
    }
}

pub(super) fn annotation_canvas_short_side() -> f64 {
    web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("annotation-canvas"))
        .map(|canvas| canvas.get_bounding_client_rect())
        .map(|bounds| bounds.width().min(bounds.height()).max(1.0))
        .unwrap_or(1_000.0)
}

pub(super) fn normalized_stroke_width(display_width: u16) -> u16 {
    normalize_stroke_width(display_width, annotation_canvas_short_side())
}

pub(super) fn displayed_stroke_width(width_milli: u16) -> f64 {
    f64::from(width_milli) * annotation_canvas_short_side() / 1_000.0
}

pub(super) fn normalize_stroke_width(display_width: u16, canvas_short_side: f64) -> u16 {
    (f64::from(display_width) * 1_000.0 / canvas_short_side.max(1.0))
        .round()
        .clamp(1.0, f64::from(kelios_project::MAX_ANNOTATION_WIDTH_MILLI)) as u16
}
