use super::*;

#[component]
pub(super) fn SourcePicker() -> Element {
    let targets = use_signal(Vec::<CaptureTargetInfo>::new);
    let kind = use_signal(|| String::from("display"));
    let mut selected_id = use_signal(String::new);
    let error = use_signal(String::new);
    let busy = use_signal(|| false);

    use_future(move || async move {
        refresh_source_picker(targets, kind, selected_id, error).await;
    });

    let visible_targets = targets
        .read()
        .iter()
        .filter(|target| target.kind == *kind.read())
        .cloned()
        .collect::<Vec<_>>();
    let kind_title = if kind.read().as_str() == "window" {
        "Choose a window"
    } else {
        "Choose a display"
    };

    rsx! {
        Stylesheets {}
        main {
            class: "source-picker-window",
            tabindex: "0",
            autofocus: true,
            onkeydown: move |event| {
                if event.key() == Key::Escape {
                    finish_source_picker(kind(), None, error, busy);
                }
            },
            header { class: "source-picker-window-header", "data-tauri-drag-region": true,
                div { class: "source-picker-window-title", "data-tauri-drag-region": true,
                    KeliosLogo {}
                    div { h1 { "{kind_title}" } p { "Select what Kelios should record" } }
                }
                button {
                    aria_label: "Cancel source selection",
                    title: "Close",
                    onmousedown: move |event| event.stop_propagation(),
                    ondoubleclick: move |event| event.stop_propagation(),
                    onclick: move |_| finish_source_picker(kind(), None, error, busy),
                    X { size: 18, stroke_width: 2 }
                }
            }
            nav { class: "source-picker-tabs", aria_label: "Capture source type",
                SourcePickerTab { label: "Displays", active: kind.read().as_str() == "display", icon: rsx! { Monitor { size: 18, stroke_width: 2 } }, onclick: move |_| switch_source_picker_kind("display", kind, selected_id, targets) }
                SourcePickerTab { label: "Windows", active: kind.read().as_str() == "window", icon: rsx! { AppWindow { size: 18, stroke_width: 2 } }, onclick: move |_| switch_source_picker_kind("window", kind, selected_id, targets) }
            }
            section { class: "source-picker-window-grid",
                if visible_targets.is_empty() {
                    div { class: "source-picker-empty",
                        Monitor { size: 28, stroke_width: 1 }
                        p { "No {kind()} sources are currently available." }
                    }
                }
                for target in visible_targets {
                    button {
                        key: "{target.id}",
                        class: if target.id == *selected_id.read() { "source-picker-window-card selected" } else { "source-picker-window-card" },
                        onclick: {
                            let id = target.id.clone();
                            move |_| selected_id.set(id.clone())
                        },
                        ondoubleclick: {
                            let id = target.id.clone();
                            move |_| finish_source_picker(kind(), Some(id.clone()), error, busy)
                        },
                        div { class: "source-picker-window-preview",
                            canvas { id: capture_preview_canvas_id(&target.id), width: "320", height: "180" }
                            span { "Loading preview…" }
                        }
                        div { class: "source-picker-window-copy",
                            strong { "{target.name}" }
                            span {
                                if target.kind == "display" {
                                    if target.primary { "Primary · {target.width}×{target.height}" } else { "{target.width}×{target.height}" }
                                } else {
                                    "Application window"
                                }
                            }
                        }
                    }
                }
            }
            if !error.read().is_empty() { p { class: "source-picker-window-error", "{error}" } }
            footer { class: "source-picker-window-footer",
                button { class: "secondary", disabled: busy(), onclick: move |_| finish_source_picker(kind(), None, error, busy), "Cancel" }
                button { class: "primary", disabled: busy() || selected_id.read().is_empty(), onclick: move |_| finish_source_picker(kind(), Some(selected_id()), error, busy), "Use this source" }
            }
        }
    }
}

async fn refresh_source_picker(
    mut targets: Signal<Vec<CaptureTargetInfo>>,
    mut kind: Signal<String>,
    mut selected_id: Signal<String>,
    mut error: Signal<String>,
) {
    error.set(String::new());
    let context_raw = invoke("get_source_picker_context", JsValue::UNDEFINED).await;
    let context =
        serde_wasm_bindgen::from_value::<SourcePickerContext>(context_raw).unwrap_or_default();
    let initial_kind = if context.kind == "window" {
        String::from("window")
    } else {
        String::from("display")
    };
    kind.set(initial_kind.clone());
    let targets_raw = invoke("list_capture_targets", JsValue::UNDEFINED).await;
    let Ok(available) = serde_wasm_bindgen::from_value::<Vec<CaptureTargetInfo>>(targets_raw)
    else {
        error.set(String::from("Could not load available capture sources."));
        show_source_picker(context.request_id).await;
        return;
    };
    let selected = available
        .iter()
        .find(|target| target.kind == initial_kind && target.id == context.selected_id)
        .or_else(|| {
            available
                .iter()
                .find(|target| target.kind == initial_kind && target.primary)
        })
        .or_else(|| available.iter().find(|target| target.kind == initial_kind))
        .map(|target| target.id.clone())
        .unwrap_or_default();
    selected_id.set(selected);
    targets.set(available.clone());
    next_animation_frame().await;
    show_source_picker(context.request_id).await;
    paint_source_previews(available, initial_kind).await;
}

async fn show_source_picker(request_id: u64) {
    let Ok(args) = serde_wasm_bindgen::to_value(&SourcePickerShowArgs { request_id }) else {
        return;
    };
    let _ = invoke("show_source_picker_window", args).await;
}

#[component]
fn SourcePickerTab(
    label: String,
    active: bool,
    icon: Element,
    onclick: EventHandler<MouseEvent>,
) -> Element {
    rsx! {
        button { class: if active { "active" } else { "" }, onclick: move |event| onclick.call(event), {icon} "{label}" }
    }
}

fn switch_source_picker_kind(
    next: &'static str,
    mut kind: Signal<String>,
    mut selected_id: Signal<String>,
    targets: Signal<Vec<CaptureTargetInfo>>,
) {
    if kind.read().as_str() == next {
        return;
    }
    kind.set(String::from(next));
    let available = targets.read().clone();
    if !available
        .iter()
        .any(|target| target.kind == next && target.id == *selected_id.read())
    {
        selected_id.set(
            available
                .iter()
                .find(|target| target.kind == next && (next != "display" || target.primary))
                .or_else(|| available.iter().find(|target| target.kind == next))
                .map(|target| target.id.clone())
                .unwrap_or_default(),
        );
    }
    spawn(async move {
        sleep_ms(40).await;
        paint_source_previews(available, String::from(next)).await;
    });
}

async fn paint_source_previews(targets: Vec<CaptureTargetInfo>, kind: String) {
    for target in targets.into_iter().filter(|target| target.kind == kind) {
        let canvas_id = capture_preview_canvas_id(&target.id);
        let Ok(args) = serde_wasm_bindgen::to_value(&CapturePreviewArgs { id: target.id }) else {
            continue;
        };
        let raw = invoke("get_capture_target_preview", args).await;
        let _ = blit_capture_preview(&canvas_id, &raw);
    }
}

fn finish_source_picker(
    kind: String,
    selected_id: Option<String>,
    mut error: Signal<String>,
    mut busy: Signal<bool>,
) {
    if busy() {
        return;
    }
    busy.set(true);
    spawn(async move {
        let args =
            serde_wasm_bindgen::to_value(&SourcePickerCompleteArgs { kind, selected_id }).unwrap();
        let raw = invoke("complete_source_picker", args).await;
        match serde_wasm_bindgen::from_value::<Ack>(raw) {
            Ok(response) if response.ok => {}
            Ok(response) => {
                error.set(
                    response
                        .error
                        .unwrap_or_else(|| String::from("Could not close the source picker.")),
                );
                busy.set(false);
            }
            Err(_) => {
                error.set(String::from("Could not close the source picker."));
                busy.set(false);
            }
        }
    });
}
