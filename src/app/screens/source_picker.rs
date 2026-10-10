use super::*;

#[component]
pub(super) fn SourcePicker(
    workspace: Signal<String>,
    targets: Signal<Vec<CaptureTargetInfo>>,
    capture_target: Signal<String>,
    capture_region: Signal<Option<CaptureRegionSelection>>,
    initial_kind: Signal<String>,
    disabled: bool,
) -> Element {
    let starting_kind = if initial_kind.read().as_str() == "window" {
        String::from("window")
    } else {
        String::from("display")
    };
    let kind = use_signal(move || starting_kind);
    let mut selected_id = use_signal(|| capture_target.read().clone());
    let picker_error = use_signal(String::new);
    let applying = use_signal(|| false);
    let mut preview_signature = use_signal(String::new);
    let mut native_previews = use_signal(|| false);
    let mut gpu_layout = use_signal(|| None::<document::Eval>);
    use_effect(move || {
        if *native_previews.read() && gpu_layout.peek().is_none() {
            gpu_layout.set(Some(document::eval(include_str!(
                "../../../assets/source-gpu-layout.js"
            ))));
        }
    });
    let apply_state = SourcePickerApplyState {
        workspace,
        targets,
        capture_target,
        capture_region,
        error: picker_error,
        applying,
    };

    use_future(move || async move {
        let mode = invoke("get_source_preview_mode", JsValue::UNDEFINED).await;
        native_previews.set(mode.as_string().as_deref() == Some("gpu"));
        refresh_source_picker(targets, kind, selected_id, picker_error).await;
    });

    use_effect(move || {
        let available = targets.read().clone();
        let active_kind = kind.read().clone();
        let current_selection = selected_id.read().clone();
        if !available
            .iter()
            .any(|target| target.kind == active_kind && target.id == current_selection)
        {
            let fallback = default_source_id(&available, &active_kind);
            if fallback != current_selection {
                selected_id.set(fallback);
            }
        }
        let ids = available
            .iter()
            .filter(|target| target.kind == active_kind)
            .map(|target| target.id.clone())
            .collect::<Vec<_>>();
        let signature = format!("{}\0{}", active_kind, ids.join("\0"));
        if *preview_signature.read() != signature {
            preview_signature.set(signature);
            start_live_source_previews(ids, picker_error);
        }
    });

    use_drop(move || {
        if let Some(layout) = *gpu_layout.peek() {
            let _ = layout.send(serde_json::json!({"stop":true}));
        }
        wasm_bindgen_futures::spawn_local(async {
            let _ = invoke("stop_capture_previews", JsValue::UNDEFINED).await;
        });
    });

    let visible_targets = targets
        .read()
        .iter()
        .filter(|target| target.kind == *kind.read())
        .cloned()
        .collect::<Vec<_>>();

    rsx! {
        main {
            class: "source-picker-page",
            tabindex: "0",
            autofocus: true,
            onkeydown: move |event| {
                if event.key() == Key::Escape && !applying() {
                    workspace.set(String::from("recorder"));
                }
            },
            header { class: "source-picker-header",
                div { class: "source-picker-back-area",
                    button {
                        class: "app-back-button",
                        aria_label: "Back to recorder",
                        title: "Back to recorder",
                        disabled: applying(),
                        onclick: move |_| workspace.set(String::from("recorder")),
                        ArrowLeft { size: 18, stroke_width: 2 }
                    }
                    h1 { "Choose source" }
                }
                button {
                    class: "app-primary-action source-picker-apply",
                    disabled: disabled || applying() || selected_id.read().is_empty(),
                    onclick: move |_| apply_source_picker_selection(
                        kind(),
                        selected_id(),
                        apply_state,
                    ),
                    if applying() { "Checking…" } else { "Use source" }
                }
            }
            nav { class: "source-picker-tabs app-segmented-switch", aria_label: "Capture source type",
                SourcePickerTab {
                    label: "Displays",
                    active: kind.read().as_str() == "display",
                    onclick: move |_| switch_source_picker_kind("display", kind, selected_id, targets),
                }
                SourcePickerTab {
                    label: "Windows",
                    active: kind.read().as_str() == "window",
                    onclick: move |_| switch_source_picker_kind("window", kind, selected_id, targets),
                }
            }
            section { class: "source-picker-grid",
                if visible_targets.is_empty() {
                    div { class: "source-picker-empty",
                        Monitor { size: 28, stroke_width: 2 }
                        strong { "No {kind()} sources found" }
                        p { "Open a window or connect a display, then return here." }
                    }
                }
                for target in visible_targets {
                    button {
                        key: "{target.id}",
                        class: if target.id == *selected_id.read() { "source-picker-card selected" } else { "source-picker-card" },
                        aria_pressed: target.id == *selected_id.read(),
                        onclick: {
                            let id = target.id.clone();
                            move |_| selected_id.set(id.clone())
                        },
                        ondoubleclick: {
                            let id = target.id.clone();
                            let target_kind = target.kind.clone();
                            move |_| apply_source_picker_selection(
                                target_kind.clone(),
                                id.clone(),
                                apply_state,
                            )
                        },
                        div { class: "source-picker-preview",
                            SourcePreview {id:target.id.clone(),native_previews}
                            span { "Loading preview…" }
                        }
                        div { class: "source-picker-copy",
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
            if !picker_error.read().is_empty() {
                p { class: "source-picker-error", role: "alert", "{picker_error}" }
            }
        }
    }
}

/// Each card owns one request at a time; a slow window cannot hold up the
/// other previews. Unmounting cancels the task, and offscreen cards stay idle.
#[component]
fn SourcePreview(id: String, native_previews: Signal<bool>) -> Element {
    let canvas_id = capture_preview_canvas_id(&id);
    let task_canvas = canvas_id.clone();
    let task_id = id.clone();
    use_future(move || {
        let id = task_id.clone();
        let task_canvas = task_canvas.clone();
        async move {
            let mut after = None;
            loop {
                next_animation_frame().await;
                if *native_previews.peek() {
                    sleep_ms(250).await;
                    continue;
                }
                let window = web_sys::window();
                let visible = window
                    .as_ref()
                    .and_then(|w| w.document())
                    .and_then(|d| d.get_element_by_id(&task_canvas))
                    .is_some_and(|canvas| {
                        let rect = canvas.get_bounding_client_rect();
                        let height = window
                            .as_ref()
                            .and_then(|w| w.inner_height().ok())
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0);
                        let width = window
                            .as_ref()
                            .and_then(|w| w.inner_width().ok())
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0);
                        rect.width() > 0.0
                            && rect.height() > 0.0
                            && rect.bottom() > 0.0
                            && rect.top() < height
                            && rect.right() > 0.0
                            && rect.left() < width
                    });
                if !visible {
                    sleep_ms(150).await;
                    continue;
                }
                let Ok(args) = serde_wasm_bindgen::to_value(&CapturePreviewArgs {
                    id: id.clone(),
                    after,
                }) else {
                    continue;
                };
                let raw = invoke("get_capture_preview_frame", args).await;
                if let Some(sequence) = blit_capture_preview(&task_canvas, &raw) {
                    after = Some(sequence);
                }
            }
        }
    });
    rsx! {canvas {id:canvas_id,"data-source-id":id,width:"320",height:"180"}}
}

async fn refresh_source_picker(
    mut targets: Signal<Vec<CaptureTargetInfo>>,
    kind: Signal<String>,
    mut selected_id: Signal<String>,
    mut error: Signal<String>,
) {
    error.set(String::new());
    let targets_raw = invoke("list_capture_targets", JsValue::UNDEFINED).await;
    let Ok(available) = serde_wasm_bindgen::from_value::<Vec<CaptureTargetInfo>>(targets_raw)
    else {
        error.set(String::from("Could not load available capture sources."));
        return;
    };
    let active_kind = kind.read().clone();
    let current_selection = selected_id.read().clone();
    let selected = available
        .iter()
        .find(|target| target.kind == active_kind && target.id == current_selection)
        .or_else(|| {
            available
                .iter()
                .find(|target| target.kind == active_kind && target.primary)
        })
        .or_else(|| available.iter().find(|target| target.kind == active_kind))
        .map(|target| target.id.clone())
        .unwrap_or_default();
    selected_id.set(selected);
    targets.set(available);
}

#[component]
fn SourcePickerTab(label: String, active: bool, onclick: EventHandler<MouseEvent>) -> Element {
    rsx! {
        button {
            class: if active { "active" } else { "" },
            aria_pressed: active,
            onclick: move |event| onclick.call(event),
            "{label}"
        }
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
    let available = targets.read();
    selected_id.set(default_source_id(&available, next));
}

fn default_source_id(targets: &[CaptureTargetInfo], kind: &str) -> String {
    targets
        .iter()
        .find(|target| target.kind == kind && (kind != "display" || target.primary))
        .or_else(|| targets.iter().find(|target| target.kind == kind))
        .map(|target| target.id.clone())
        .unwrap_or_default()
}

#[derive(Clone, Copy)]
struct SourcePickerApplyState {
    workspace: Signal<String>,
    targets: Signal<Vec<CaptureTargetInfo>>,
    capture_target: Signal<String>,
    capture_region: Signal<Option<CaptureRegionSelection>>,
    error: Signal<String>,
    applying: Signal<bool>,
}

fn apply_source_picker_selection(kind: String, selected_id: String, state: SourcePickerApplyState) {
    let SourcePickerApplyState {
        mut workspace,
        mut targets,
        mut capture_target,
        mut capture_region,
        mut error,
        mut applying,
    } = state;
    if applying() || selected_id.is_empty() {
        return;
    }
    applying.set(true);
    error.set(String::new());
    spawn(async move {
        let raw = invoke("list_capture_targets", JsValue::UNDEFINED).await;
        match serde_wasm_bindgen::from_value::<Vec<CaptureTargetInfo>>(raw) {
            Ok(available)
                if available
                    .iter()
                    .any(|target| target.kind == kind && target.id == selected_id) =>
            {
                targets.set(available);
                capture_target.set(selected_id);
                capture_region.set(None);
                workspace.set(String::from("recorder"));
            }
            Ok(available) => {
                targets.set(available);
                error.set(String::from(
                    "That source is no longer available. Choose another source.",
                ));
            }
            Err(_) => error.set(String::from(
                "Could not verify the selected capture source.",
            )),
        }
        applying.set(false);
    });
}

fn start_live_source_previews(ids: Vec<String>, mut error: Signal<String>) {
    spawn(async move {
        let Ok(args) = serde_wasm_bindgen::to_value(&CapturePreviewStartArgs { ids }) else {
            error.set(String::from("Could not prepare live source previews."));
            return;
        };
        let raw = invoke("start_capture_previews", args).await;
        match serde_wasm_bindgen::from_value::<Ack>(raw) {
            Ok(response) if response.ok => {}
            Ok(response) => error.set(
                response
                    .error
                    .unwrap_or_else(|| String::from("Could not start live source previews.")),
            ),
            Err(_) => error.set(String::from("Could not start live source previews.")),
        }
    });
}
