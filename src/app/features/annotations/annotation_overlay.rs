use super::annotation_toolbar::AnnotationToolbar;
use super::*;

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
    let tool = use_signal(|| AnnotationTool::Pen);
    let color = use_signal(|| COLORS[0]);
    let width = use_signal(|| 6u16);
    let mut drawing = use_signal(|| false);
    let mut pointer_id = use_signal(|| None::<i32>);
    let mut was_recording = use_signal(|| false);
    let mut last_publish_ms = use_signal(|| 0.0f64);

    let mut finish_stroke = move || {
        drawing.set(false);
        pointer_id.set(None);
        let mut next = scene.read().clone();
        next.revision = next.revision.wrapping_add(1).max(1);
        scene.set(next.clone());
        publish_scene(next, true);
    };
    use_future(move || async move {
        super::overlays::set_transparent_document_background();
        loop {
            if let Ok(next) = serde_wasm_bindgen::from_value::<StatusInfo>(
                invoke("get_status", JsValue::UNDEFINED).await,
            ) {
                if !next.annotation_active && status.read().annotation_active {
                    let mut cleared = scene.read().clone();
                    cleared.revision = cleared.revision.wrapping_add(1).max(1);
                    cleared.strokes.clear();
                    scene.set(cleared.clone());
                    undo.set(Vec::new());
                    redo.set(Vec::new());
                    publish_scene(cleared, true);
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
                }
                was_recording.set(next.recording);
                status.set(next);
            }
            sleep_ms(80).await;
        }
    });

    let close_mode = move || async move {
        drawing.set(false);
        pointer_id.set(None);
        let mut cleared = scene.read().clone();
        cleared.revision = cleared.revision.wrapping_add(1).max(1);
        cleared.strokes.clear();
        scene.set(cleared.clone());
        undo.set(Vec::new());
        redo.set(Vec::new());
        publish_scene(cleared, true);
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
                    spawn(close_mode());
                    return;
                }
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
                class: "annotation-canvas",
                style: "cursor: url('{ANNOTATION_PENCIL_CURSOR}') 3 29, crosshair;",
                view_box: "0 0 10000 10000",
                preserve_aspect_ratio: "none",
                onpointerdown: move |event| {
                    if !status.read().annotation_active { return; }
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
                    let erasing = tool() == AnnotationTool::Pen && width() == 0;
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
                    color,
                    width,
                    scene,
                    undo,
                    redo,
                    on_close: move |_| { spawn(close_mode()); }
                }
            }
        }
    }
}

fn normalized_pointer(x: f64, y: f64) -> AnnotationPoint {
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

fn annotation_canvas_short_side() -> f64 {
    web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("annotation-canvas"))
        .map(|canvas| canvas.get_bounding_client_rect())
        .map(|bounds| bounds.width().min(bounds.height()).max(1.0))
        .unwrap_or(1_000.0)
}

fn normalized_stroke_width(display_width: u16) -> u16 {
    normalize_stroke_width(display_width, annotation_canvas_short_side())
}

fn displayed_stroke_width(width_milli: u16) -> f64 {
    f64::from(width_milli) * annotation_canvas_short_side() / 1_000.0
}

fn normalize_stroke_width(display_width: u16, canvas_short_side: f64) -> u16 {
    (f64::from(display_width) * 1_000.0 / canvas_short_side.max(1.0))
        .round()
        .clamp(
            1.0,
            f64::from(kelios_project::MAX_ANNOTATION_WIDTH_MILLI),
        ) as u16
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

fn erase_nearest(strokes: &mut Vec<AnnotationStroke>, point: AnnotationPoint) {
    let nearest = strokes
        .iter()
        .enumerate()
        .map(|(index, stroke)| (index, stroke_distance(stroke, point)))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((index, distance)) = nearest.filter(|(_, distance)| *distance <= 240.0) {
        let _ = distance;
        strokes.remove(index);
    }
}

fn stroke_distance(stroke: &AnnotationStroke, point: AnnotationPoint) -> f64 {
    let Some(first) = stroke.points.first().copied() else {
        return f64::INFINITY;
    };
    let end = stroke.points.last().copied().unwrap_or(first);
    match stroke.tool {
        AnnotationTool::Rectangle => {
            let corners = [
                first,
                AnnotationPoint {
                    x: end.x,
                    y: first.y,
                },
                end,
                AnnotationPoint {
                    x: first.x,
                    y: end.y,
                },
                first,
            ];
            corners
                .windows(2)
                .map(|pair| distance_to_segment(point, pair[0], pair[1]))
                .fold(f64::INFINITY, f64::min)
        }
        AnnotationTool::Ellipse => {
            let center = (
                (f64::from(first.x) + f64::from(end.x)) * 0.5,
                (f64::from(first.y) + f64::from(end.y)) * 0.5,
            );
            let radii = (
                f64::from(first.x.abs_diff(end.x)) * 0.5,
                f64::from(first.y.abs_diff(end.y)) * 0.5,
            );
            let mut previous = AnnotationPoint {
                x: (center.0 + radii.0).clamp(0.0, 10_000.0) as u16,
                y: center.1.clamp(0.0, 10_000.0) as u16,
            };
            let mut distance = f64::INFINITY;
            for step in 1..=32 {
                let angle = std::f64::consts::TAU * f64::from(step) / 32.0;
                let next = AnnotationPoint {
                    x: (center.0 + radii.0 * angle.cos()).clamp(0.0, 10_000.0) as u16,
                    y: (center.1 + radii.1 * angle.sin()).clamp(0.0, 10_000.0) as u16,
                };
                distance = distance.min(distance_to_segment(point, previous, next));
                previous = next;
            }
            distance
        }
        _ => stroke
            .points
            .windows(2)
            .map(|pair| distance_to_segment(point, pair[0], pair[1]))
            .reduce(f64::min)
            .unwrap_or_else(|| point_distance(first, point)),
    }
}

fn distance_to_segment(
    point: AnnotationPoint,
    start: AnnotationPoint,
    end: AnnotationPoint,
) -> f64 {
    let (px, py) = (f64::from(point.x), f64::from(point.y));
    let (ax, ay) = (f64::from(start.x), f64::from(start.y));
    let (bx, by) = (f64::from(end.x), f64::from(end.y));
    let (dx, dy) = (bx - ax, by - ay);
    let length_squared = dx * dx + dy * dy;
    if length_squared <= f64::EPSILON {
        return (px - ax).hypot(py - ay);
    }
    let t = (((px - ax) * dx + (py - ay) * dy) / length_squared).clamp(0.0, 1.0);
    (px - (ax + dx * t)).hypot(py - (ay + dy * t))
}

fn point_distance(a: AnnotationPoint, b: AnnotationPoint) -> f64 {
    (f64::from(a.x) - f64::from(b.x)).hypot(f64::from(a.y) - f64::from(b.y))
}

pub(super) fn css_color(color: [u8; 4]) -> String {
    format!(
        "rgba({}, {}, {}, {:.3})",
        color[0],
        color[1],
        color[2],
        f64::from(color[3]) / 255.0
    )
}

pub(super) fn stroke_path(stroke: &AnnotationStroke) -> String {
    let Some(first) = stroke.points.first() else {
        return String::new();
    };
    let end = stroke.points.last().unwrap_or(first);
    match stroke.tool {
        AnnotationTool::Pen | AnnotationTool::Highlighter => stroke
            .points
            .iter()
            .enumerate()
            .map(|(index, point)| {
                format!(
                    "{}{} {}",
                    if index == 0 { "M" } else { "L" },
                    point.x,
                    point.y
                )
            })
            .collect::<Vec<_>>()
            .join(" "),
        AnnotationTool::Line => format!("M{} {} L{} {}", first.x, first.y, end.x, end.y),
        AnnotationTool::Rectangle => format!(
            "M{} {} H{} V{} H{} Z",
            first.x, first.y, end.x, end.y, first.x
        ),
        AnnotationTool::Ellipse => {
            let rx = first.x.abs_diff(end.x) / 2;
            let ry = first.y.abs_diff(end.y) / 2;
            let cx = (u32::from(first.x) + u32::from(end.x)) / 2;
            let cy = (u32::from(first.y) + u32::from(end.y)) / 2;
            format!(
                "M{} {} a{} {} 0 1 0 -{} 0 a{} {} 0 1 0 {} 0",
                cx + u32::from(rx),
                cy,
                rx,
                ry,
                u32::from(rx) * 2,
                rx,
                ry,
                u32::from(rx) * 2
            )
        }
        AnnotationTool::Arrow => {
            let angle = (f64::from(end.y) - f64::from(first.y))
                .atan2(f64::from(end.x) - f64::from(first.x));
            let length = point_distance(*first, *end)
                .mul_add(0.22, 0.0)
                .clamp(180.0, 520.0);
            let wing = |offset: f64| {
                (
                    f64::from(end.x) + (angle + offset).cos() * length,
                    f64::from(end.y) + (angle + offset).sin() * length,
                )
            };
            let a = wing(2.55);
            let b = wing(-2.55);
            format!(
                "M{} {} L{} {} M{} {} L{:.0} {:.0} M{} {} L{:.0} {:.0}",
                first.x, first.y, end.x, end.y, end.x, end.y, a.0, a.1, end.x, end.y, b.0, b.1
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::normalize_stroke_width;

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
