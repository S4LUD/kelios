use super::annotation_toolbar::AnnotationToolbar;
use super::*;

#[path = "overlay/input_geometry.rs"]
mod input_geometry;
#[path = "overlay/stroke_geometry.rs"]
mod stroke_geometry;

use input_geometry::{
    annotation_toolbar_regions, displayed_stroke_width, next_drawing_enabled,
    normalized_pointer, normalized_stroke_width,
};
use stroke_geometry::{erase_nearest, point_distance};
#[cfg(test)]
use input_geometry::normalize_stroke_width;
pub(super) use stroke_geometry::{css_color, stroke_path};

static ANNOTATION_PENCIL_CURSOR: Asset = asset!("/assets/cursors/pencil.svg");

pub(super) const COLORS: [[u8; 4]; 5] = [
    [255, 91, 105, 255],
    [255, 210, 74, 255],
    [88, 220, 148, 255],
    [104, 198, 255, 255],
    [255, 255, 255, 255],
];

pub(super) fn AnnotationOverlay() -> Element {
    let mut status = use_signal(StatusInfo::default);
    let mut scene = use_signal(AnnotationScene::default);
    let mut undo = use_signal(Vec::<Vec<AnnotationStroke>>::new);
    let mut redo = use_signal(Vec::<Vec<AnnotationStroke>>::new);
    let mut tool = use_signal(|| AnnotationTool::Pen);
    let mut drawing_enabled = use_signal(|| false);
    let mut erasing = use_signal(|| false);
    let mut input_generation = use_signal(|| 0u64);
    let color = use_signal(|| COLORS[0]);
    let width = use_signal(|| 6u16);
    let mut drawing = use_signal(|| false);
    let mut pointer_id = use_signal(|| None::<i32>);
    let mut was_recording = use_signal(|| false);
    let mut last_publish_ms = use_signal(|| 0.0f64);

    let mut finish_stroke = move || {
        if !drawing() {
            return;
        }
        if let Some(id) = pointer_id() {
            if let Some(element) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.get_element_by_id("annotation-canvas"))
            {
                let _ = element.release_pointer_capture(id);
            }
        }
        drawing.set(false);
        pointer_id.set(None);
        let mut next = scene.read().clone();
        next.revision = next.revision.wrapping_add(1).max(1);
        scene.set(next.clone());
        publish_scene(next, true);
    };
    use_future(move || async move {
        super::overlays::set_transparent_document_background();
        let mut status_tick = 0u8;
        loop {
            if status_tick == 0 {
                if let Ok(next) = serde_wasm_bindgen::from_value::<StatusInfo>(
                    invoke("get_status", JsValue::UNDEFINED).await,
                ) {
                    if next.annotation_active != status.read().annotation_active {
                        finish_stroke();
                        drawing_enabled.set(false);
                    }
                    if next.recording && !was_recording() {
                        let empty = AnnotationScene {
                            revision: scene.read().revision.wrapping_add(1).max(1),
                            ..Default::default()
                        };
                        scene.set(empty);
                        undo.set(Vec::new());
                        redo.set(Vec::new());
                        drawing.set(false);
                        pointer_id.set(None);
                        drawing_enabled.set(false);
                    }
                    was_recording.set(next.recording);
                    status.set(next);
                }
            }
            status_tick = (status_tick + 1) % 3;
            let generation = input_generation();
            let regions = annotation_toolbar_regions();
            let args = serde_json::json!({"generation": generation, "drawing": drawing_enabled() && status.read().annotation_active, "regions": regions});
            if let Ok(args) = serde_wasm_bindgen::to_value(&args) {
                if let Ok(response) = serde_wasm_bindgen::from_value::<serde_json::Value>(
                    invoke("set_annotation_input_mode", args).await,
                ) {
                    if let Some(current) = response.get("data").and_then(|v| v.as_u64()) {
                        if current != generation {
                            finish_stroke();
                            drawing_enabled.set(false);
                            input_generation.set(current);
                        }
                    }
                }
            }
            sleep_ms(32).await;
        }
    });

    let close_mode = move || async move {
        finish_stroke();
        drawing_enabled.set(false);
        let _ = invoke("close_annotation_mode", JsValue::UNDEFINED).await;
    };

    rsx! {
        Stylesheets {}
        main {
            id: "annotation-root",
            class: if status.read().annotation_active { "annotation-root active" } else { "annotation-root" },
            tabindex: "0",
            onkeydown: move |event| {
                if event.key() == Key::Escape {
                    event.prevent_default();
                    finish_stroke();
                    drawing_enabled.set(false);
                    return;
                }
                if !drawing_enabled() { return; }
                let modifiers = event.modifiers();
                let command = modifiers.contains(Modifiers::CONTROL) || modifiers.contains(Modifiers::META);
                let shift = modifiers.contains(Modifiers::SHIFT);
                let key = event.key();
                let is_z = matches!(&key, Key::Character(value) if value.eq_ignore_ascii_case("z"));
                let is_y = matches!(&key, Key::Character(value) if value.eq_ignore_ascii_case("y"));
                if command && (is_z || is_y) {
                    event.prevent_default();
                    if (is_z && shift) || is_y {
                        restore_history(scene, redo, undo);
                    } else {
                        restore_history(scene, undo, redo);
                    }
                }
            },
            svg {
                id: "annotation-canvas",
                class: if drawing_enabled() { "annotation-canvas drawing" } else { "annotation-canvas interacting" },
                style: if drawing_enabled() { format!("cursor: url('{ANNOTATION_PENCIL_CURSOR}') 3 29, crosshair;") } else { "cursor: default;".to_owned() },
                view_box: "0 0 10000 10000",
                preserve_aspect_ratio: "none",
                onpointerdown: move |event| {
                    if !status.read().annotation_active || !drawing_enabled() { return; }
                    if event.data().trigger_button()
                        != Some(dioxus::html::input_data::MouseButton::Primary) { return; }
                    event.prevent_default();
                    let id = event.data().pointer_id();
                    let coordinates = event.data().client_coordinates();
                    let point = normalized_pointer(coordinates.x, coordinates.y);
                    if let Some(element) = web_sys::window()
                        .and_then(|window| window.document())
                        .and_then(|document| document.get_element_by_id("annotation-canvas"))
                        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
                    {
                        let _ = element.set_pointer_capture(id);
                    }
                    let erasing = erasing();
                    if !erasing && scene.read().strokes.len() >= kelios_project::MAX_ANNOTATION_STROKES {
                        return;
                    }
                    let before = scene.read().strokes.clone();
                    push_history(undo, before);
                    redo.set(Vec::new());
                    let mut next = scene.read().clone();
                    next.revision = next.revision.wrapping_add(1).max(1);
                    if erasing {
                        erase_nearest(&mut next.strokes, point);
                    } else {
                        let chosen_tool = tool();
                        let mut rgba = color();
                        if chosen_tool == AnnotationTool::Highlighter { rgba[3] = 92; }
                        let display_width = if chosen_tool == AnnotationTool::Highlighter {
                            width().max(3).saturating_mul(3)
                        } else {
                            width().max(1)
                        };
                        next.strokes.push(AnnotationStroke {
                            id: next.revision,
                            tool: chosen_tool,
                            color: rgba,
                            width_milli: normalized_stroke_width(display_width),
                            points: if matches!(chosen_tool, AnnotationTool::Pen | AnnotationTool::Highlighter) {
                                vec![point]
                            } else {
                                vec![point, point]
                            },
                        });
                        drawing.set(true);
                        pointer_id.set(Some(id));
                    }
                    scene.set(next.clone());
                    last_publish_ms.set(js_sys::Date::now());
                    publish_scene(next, true);
                },
                onpointermove: move |event| {
                    if pointer_id() != Some(event.data().pointer_id()) { return; }
                    if !event.data().held_buttons().contains(dioxus::html::input_data::MouseButton::Primary) {
                        finish_stroke();
                        return;
                    }
                    if !drawing() { return; }
                    event.prevent_default();
                    let coordinates = event.data().client_coordinates();
                    let point = normalized_pointer(coordinates.x, coordinates.y);
                    let mut next = scene.read().clone();
                    let points_in_scene = next
                        .strokes
                        .iter()
                        .map(|stroke| stroke.points.len())
                        .sum::<usize>();
                    let Some(stroke) = next.strokes.last_mut() else { return; };
                    if matches!(stroke.tool, AnnotationTool::Pen | AnnotationTool::Highlighter) {
                        if stroke.points.last().is_some_and(|last| point_distance(*last, point) < 12.0) {
                            return;
                        }
                        if points_in_scene >= kelios_project::MAX_ANNOTATION_POINTS { return; }
                        stroke.points.push(point);
                    } else if let Some(end) = stroke.points.last_mut() {
                        *end = point;
                    }
                    next.revision = next.revision.wrapping_add(1).max(1);
                    scene.set(next.clone());
                    let now = js_sys::Date::now();
                    // Publish at display cadence so recorded annotation points
                    // do not trail the compositor's cursor by multiple frames.
                    if now - last_publish_ms() >= 16.0 {
                        last_publish_ms.set(now);
                        publish_scene(next, true);
                    }
                },
                onpointerup: move |event| {
                    if pointer_id() != Some(event.data().pointer_id()) { return; }
                    finish_stroke();
                },
                onpointercancel: move |_| {
                    finish_stroke();
                },
                for stroke in scene.read().strokes.iter() {
                    path {
                        key: "{stroke.id}",
                        d: "{stroke_path(stroke)}",
                        fill: "none",
                        stroke: "{css_color(stroke.color)}",
                        stroke_width: "{displayed_stroke_width(stroke.width_milli)}",
                        vector_effect: "non-scaling-stroke",
                        stroke_linecap: "round",
                        stroke_linejoin: "round"
                    }
                }
            }
            if status.read().annotation_active {
                AnnotationToolbar {
                    tool,
                    drawing_enabled,
                    erasing,
                    color,
                    width,
                    scene,
                    undo,
                    redo,
                    on_close: move |_| { spawn(close_mode()); },
                    on_select_tool: move |(chosen, erase)| {
                        finish_stroke();
                        let enabled = next_drawing_enabled(drawing_enabled(), tool(), erasing(), chosen, erase);
                        tool.set(chosen);
                        erasing.set(erase);
                        drawing_enabled.set(enabled);
                    }
                }
            }
        }
    }
}

pub(super) fn publish_scene(scene: AnnotationScene, committed: bool) {
    spawn(async move {
        if let Ok(args) = serde_wasm_bindgen::to_value(&AnnotationSceneArgs { scene, committed }) {
            let _ = invoke("set_annotation_scene", args).await;
        }
    });
}

pub(super) fn restore_history(
    mut scene: Signal<AnnotationScene>,
    mut source: Signal<Vec<Vec<AnnotationStroke>>>,
    destination: Signal<Vec<Vec<AnnotationStroke>>>,
) {
    let Some(strokes) = source.write().pop() else {
        return;
    };
    push_history(destination, scene.read().strokes.clone());
    let mut next = scene.read().clone();
    next.revision = next.revision.wrapping_add(1).max(1);
    next.strokes = strokes;
    scene.set(next.clone());
    publish_scene(next, true);
}

pub(super) fn push_history(
    mut history: Signal<Vec<Vec<AnnotationStroke>>>,
    strokes: Vec<AnnotationStroke>,
) {
    let mut history = history.write();
    if history.len() == 100 {
        history.remove(0);
    }
    history.push(strokes);
}

#[cfg(test)]
mod tests {
    use super::{normalize_stroke_width, next_drawing_enabled};
    use kelios_project::AnnotationTool;

    #[test]
    fn every_tool_can_be_selected_deselected_and_switched_without_resetting_preferences() {
        for chosen in [AnnotationTool::Pen, AnnotationTool::Highlighter, AnnotationTool::Line,
            AnnotationTool::Arrow, AnnotationTool::Rectangle, AnnotationTool::Ellipse] {
            assert!(next_drawing_enabled(false, AnnotationTool::Pen, false, chosen, false));
            assert!(!next_drawing_enabled(true, chosen, false, chosen, false));
            assert!(next_drawing_enabled(false, chosen, false, chosen, false));
        }
        assert!(next_drawing_enabled(true, AnnotationTool::Pen, false, AnnotationTool::Pen, true));
        assert!(!next_drawing_enabled(true, AnnotationTool::Pen, true, AnnotationTool::Pen, true));
        assert!(next_drawing_enabled(true, AnnotationTool::Pen, true, AnnotationTool::Highlighter, false));
    }

    #[test]
    fn stroke_width_tracks_the_selected_area_size() {
        let full_display = normalize_stroke_width(30, 1_080.0);
        let small_area = normalize_stroke_width(30, 300.0);

        assert_eq!(full_display, 28);
        assert_eq!(small_area, 100);
        assert!((f64::from(full_display) * 1_080.0 / 1_000.0 - 30.0).abs() < 0.5);
        assert_eq!(f64::from(small_area) * 300.0 / 1_000.0, 30.0);
    }

    #[test]
    fn thick_highlighter_survives_the_minimum_capture_area() {
        let width = normalize_stroke_width(30, 32.0);
        assert_eq!(width, 938);
        assert!((f64::from(width) * 32.0 / 1_000.0 - 30.0).abs() < 0.1);
    }
}
