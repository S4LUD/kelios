use super::overlays::set_transparent_document_background;
use super::*;

#[path = "area_selection/geometry.rs"]
mod geometry;

use geometry::{
    ResizeCorner, SelectionRect, initial_selection_rect, move_rect, rect_from_points, resize_rect,
    selection_actions_style, selection_dimensions,
};

#[derive(Clone, Copy)]
enum PointerOperation {
    Draw {
        start_x: f64,
        start_y: f64,
    },
    Move {
        start_x: f64,
        start_y: f64,
        origin: SelectionRect,
    },
    Resize {
        corner: ResizeCorner,
        origin: SelectionRect,
    },
}

#[component]
pub(super) fn AreaSelectionOverlay() -> Element {
    let mut request = use_signal(AreaPickerRequest::default);
    let mut observed_request_id = use_signal(|| 0u64);
    let mut selection = use_signal(|| None::<SelectionRect>);
    let mut operation = use_signal(|| None::<PointerOperation>);
    let mut pointer_id = use_signal(|| None::<i32>);
    let mut locked = use_signal(|| false);
    let error = use_signal(String::new);

    use_future(move || async move {
        set_transparent_document_background();
        loop {
            let raw = invoke("get_area_selection_request", JsValue::UNDEFINED).await;
            if let Ok(next) = serde_wasm_bindgen::from_value::<AreaPickerRequest>(raw)
                && next.active
                && next.request_id != observed_request_id()
            {
                observed_request_id.set(next.request_id);
                selection.set(initial_selection_rect(&next));
                operation.set(None);
                pointer_id.set(None);
                locked.set(false);
                request.set(next);
                focus_area_selection_root();
            }
            sleep_ms(50).await;
        }
    });

    let current = request.read().clone();
    let selected = selection();
    let selection_style = selected.map(|rect| {
        format!(
            "left:{:.2}px;top:{:.2}px;width:{:.2}px;height:{:.2}px",
            rect.left, rect.top, rect.width, rect.height
        )
    });
    let dimensions = selected.map(|rect| selection_dimensions(rect, &current));
    let actions_style = selected.map(selection_actions_style);

    rsx! {
        Stylesheets {}
        main {
            id: "area-selection-root",
            class: if locked() { "area-selection-root locked" } else { "area-selection-root" },
            tabindex: "0",
            autofocus: true,
            onkeydown: move |event| match event.key() {
                Key::Escape if !locked() => complete_area_picker(current.request_id, None, error, locked),
                Key::Enter if !locked() && selection.read().is_some() => {
                    locked.set(true);
                    complete_area_picker(current.request_id, selection(), error, locked)
                }
                _ => {}
            },
            onpointerdown: move |event| {
                if locked() { return; }
                if event.data().trigger_button()
                    != Some(dioxus::html::input_data::MouseButton::Primary)
                {
                    return;
                }
                event.prevent_default();
                let point = event.data().client_coordinates();
                let id = event.data().pointer_id();
                capture_area_pointer(id);
                pointer_id.set(Some(id));
                operation.set(Some(PointerOperation::Draw {
                    start_x: point.x,
                    start_y: point.y,
                }));
                selection.set(Some(SelectionRect {
                    left: point.x,
                    top: point.y,
                    width: 0.0,
                    height: 0.0,
                }));
            },
            onpointermove: move |event| {
                if locked() { return; }
                if pointer_id() != Some(event.data().pointer_id()) {
                    return;
                }
                let Some(active) = operation() else { return; };
                event.prevent_default();
                let point = event.data().client_coordinates();
                let (viewport_width, viewport_height) = viewport_size();
                let next = match active {
                    PointerOperation::Draw { start_x, start_y } => rect_from_points(
                        start_x,
                        start_y,
                        point.x,
                        point.y,
                        viewport_width,
                        viewport_height,
                    ),
                    PointerOperation::Move { start_x, start_y, origin } => {
                        move_rect(origin, point.x - start_x, point.y - start_y, viewport_width, viewport_height)
                    }
                    PointerOperation::Resize { corner, origin } => {
                        resize_rect(origin, corner, point.x, point.y, viewport_width, viewport_height)
                    }
                };
                selection.set(Some(next));
            },
            onpointerup: move |event| {
                if pointer_id() == Some(event.data().pointer_id()) {
                    release_area_pointer(event.data().pointer_id());
                    pointer_id.set(None);
                    operation.set(None);
                }
            },
            onpointercancel: move |event| {
                if pointer_id() == Some(event.data().pointer_id()) {
                    pointer_id.set(None);
                    operation.set(None);
                }
            },

            if !locked() {
                div { class: "area-selection-instructions",
                    strong { if selected.is_some() { "Adjust the area, then start recording" } else { "Drag to select a recording area" } }
                    span { "Press Enter to start · Esc to cancel" }
                }
            }

            if let Some(style) = selection_style {
                div {
                    class: if locked() { "area-selection-box locked" } else { "area-selection-box" },
                    style: "{style}",
                    onpointerdown: move |event| {
                        if locked() { return; }
                        if event.data().trigger_button()
                            != Some(dioxus::html::input_data::MouseButton::Primary)
                        {
                            return;
                        }
                        event.stop_propagation();
                        event.prevent_default();
                        let Some(origin) = selection() else { return; };
                        let point = event.data().client_coordinates();
                        let id = event.data().pointer_id();
                        capture_area_pointer(id);
                        pointer_id.set(Some(id));
                        operation.set(Some(PointerOperation::Move {
                            start_x: point.x,
                            start_y: point.y,
                            origin,
                        }));
                    },
                    if !locked() && let Some((width, height)) = dimensions {
                        output { class: "area-selection-size", "{width} × {height}" }
                    }
                    if !locked() {
                        SelectionHandle { class: "north-west", corner: ResizeCorner::NorthWest, selection, operation, pointer_id }
                        SelectionHandle { class: "north", corner: ResizeCorner::North, selection, operation, pointer_id }
                        SelectionHandle { class: "north-east", corner: ResizeCorner::NorthEast, selection, operation, pointer_id }
                        SelectionHandle { class: "east", corner: ResizeCorner::East, selection, operation, pointer_id }
                        SelectionHandle { class: "south-west", corner: ResizeCorner::SouthWest, selection, operation, pointer_id }
                        SelectionHandle { class: "south", corner: ResizeCorner::South, selection, operation, pointer_id }
                        SelectionHandle { class: "south-east", corner: ResizeCorner::SouthEast, selection, operation, pointer_id }
                        SelectionHandle { class: "west", corner: ResizeCorner::West, selection, operation, pointer_id }
                    }
                }
            }

            if !locked() && let Some(style) = actions_style {
                div {
                    class: "area-selection-actions attached",
                    style: "{style}",
                    onpointerdown: move |event| event.stop_propagation(),
                    button {
                        class: "area-selection-cancel",
                        onclick: move |_| complete_area_picker(current.request_id, None, error, locked),
                        "Cancel"
                    }
                    button {
                        class: "area-selection-confirm",
                        disabled: selected.is_none_or(|rect| rect.width < 8.0 || rect.height < 8.0),
                        onclick: move |_| {
                            locked.set(true);
                            complete_area_picker(current.request_id, selection(), error, locked);
                        },
                        span { class: "area-selection-record-dot" }
                        "Start recording"
                    }
                }
            } else if !locked() {
                div {
                    class: "area-selection-actions waiting",
                    onpointerdown: move |event| event.stop_propagation(),
                    button {
                        class: "area-selection-cancel",
                        onclick: move |_| complete_area_picker(current.request_id, None, error, locked),
                        "Cancel"
                    }
                }
            }
            if !error.read().is_empty() {
                p { class: "area-selection-error", role: "alert", "{error}" }
            }
        }
    }
}

#[component]
fn SelectionHandle(
    class: &'static str,
    corner: ResizeCorner,
    selection: Signal<Option<SelectionRect>>,
    mut operation: Signal<Option<PointerOperation>>,
    mut pointer_id: Signal<Option<i32>>,
) -> Element {
    rsx! {
        button {
            class: "area-selection-handle {class}",
            aria_label: "Resize recording area",
            onpointerdown: move |event| {
                if event.data().trigger_button()
                    != Some(dioxus::html::input_data::MouseButton::Primary)
                {
                    return;
                }
                event.stop_propagation();
                event.prevent_default();
                let Some(origin) = selection() else { return; };
                let id = event.data().pointer_id();
                capture_area_pointer(id);
                pointer_id.set(Some(id));
                operation.set(Some(PointerOperation::Resize { corner, origin }));
            }
        }
    }
}

fn complete_area_picker(
    request_id: u64,
    selection: Option<SelectionRect>,
    mut error: Signal<String>,
    mut locked: Signal<bool>,
) {
    if request_id == 0 {
        return;
    }
    spawn(async move {
        error.set(String::new());
        if selection.is_some() {
            // Let Dioxus paint the locked, control-free boundary before the
            // native window becomes click-through. Otherwise WebView2 can
            // visually retain the last interactive frame.
            next_animation_frame().await;
            next_animation_frame().await;
        }
        let rect = selection.map(|rect| {
            let (viewport_width, viewport_height) = viewport_size();
            AreaPickerRect {
                left: rect.left,
                top: rect.top,
                width: rect.width,
                height: rect.height,
                viewport_width,
                viewport_height,
            }
        });
        let args =
            serde_wasm_bindgen::to_value(&CompleteAreaPickerArgs { request_id, rect }).unwrap();
        let raw = invoke("complete_area_selection", args).await;
        match serde_wasm_bindgen::from_value::<Ack>(raw) {
            Ok(response) if response.ok => {}
            Ok(response) => {
                locked.set(false);
                error.set(
                    response
                        .error
                        .unwrap_or_else(|| String::from("Could not start area recording.")),
                );
            }
            Err(_) => {
                locked.set(false);
                error.set(String::from("Unexpected area selector response."));
            }
        }
    });
}

fn viewport_size() -> (f64, f64) {
    web_sys::window()
        .and_then(|window| {
            Some((
                window.inner_width().ok()?.as_f64()?,
                window.inner_height().ok()?.as_f64()?,
            ))
        })
        .unwrap_or((1.0, 1.0))
}

fn focus_area_selection_root() {
    let _ = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("area-selection-root"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        .map(|element| element.focus());
}

fn capture_area_pointer(pointer_id: i32) {
    let _ = area_selection_root().map(|element| element.set_pointer_capture(pointer_id));
}

fn release_area_pointer(pointer_id: i32) {
    let _ = area_selection_root().map(|element| element.release_pointer_capture(pointer_id));
}

fn area_selection_root() -> Option<web_sys::HtmlElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id("area-selection-root")?
        .dyn_into::<web_sys::HtmlElement>()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_reverse_drag() {
        assert_eq!(
            rect_from_points(500.0, 400.0, 100.0, 50.0, 1920.0, 1080.0),
            SelectionRect {
                left: 100.0,
                top: 50.0,
                width: 400.0,
                height: 350.0,
            }
        );
    }

    #[test]
    fn keeps_moved_selection_inside_viewport() {
        let moved = move_rect(
            SelectionRect {
                left: 100.0,
                top: 100.0,
                width: 400.0,
                height: 300.0,
            },
            2_000.0,
            -500.0,
            1280.0,
            720.0,
        );
        assert_eq!((moved.left, moved.top), (880.0, 0.0));
    }

    #[test]
    fn edge_handles_resize_only_the_expected_axis() {
        let origin = SelectionRect {
            left: 100.0,
            top: 100.0,
            width: 400.0,
            height: 300.0,
        };
        let north = resize_rect(origin, ResizeCorner::North, 900.0, 40.0, 1280.0, 720.0);
        assert_eq!((north.left, north.width), (100.0, 400.0));
        assert_eq!((north.top, north.height), (40.0, 360.0));

        let east = resize_rect(origin, ResizeCorner::East, 760.0, 10.0, 1280.0, 720.0);
        assert_eq!((east.top, east.height), (100.0, 300.0));
        assert_eq!((east.left, east.width), (100.0, 660.0));
    }
}
