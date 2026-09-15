use super::*;

fn set_editor_export_interaction_locked(locked: bool) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Ok(elements) = document.query_selector_all(
        ".editor-rail, .editor-project-navigation, .editor-main > :not(.editor-window-header)",
    ) else {
        return;
    };
    for index in 0..elements.length() {
        let Some(node) = elements.item(index) else {
            continue;
        };
        let Ok(element) = node.dyn_into::<web_sys::Element>() else {
            continue;
        };
        if locked {
            let _ = element.set_attribute("inert", "");
        } else {
            let _ = element.remove_attribute("inert");
        }
    }
}

#[component]
pub(super) fn EditorExportControl(project_path: String) -> Element {
    let _project_path = project_path;
    let mut status = use_signal(EditorExportStatus::default);
    let mut error = use_signal(String::new);
    let mut dismissed_failure = use_signal(String::new);
    let mut show_completion = use_signal(|| false);
    use_future(move || async move {
        loop {
            if let Ok(next) = serde_wasm_bindgen::from_value::<EditorExportStatus>(
                invoke("get_editor_export_status", JsValue::UNDEFINED).await,
            ) {
                set_editor_export_interaction_locked(next.state == "running");
                if next.state == "running" {
                    show_completion.set(true);
                } else if matches!(next.state.as_str(), "idle" | "canceled" | "failed") {
                    show_completion.set(false);
                }
                status.set(next);
            }
            sleep_ms(if status.read().state == "running" {
                180
            } else {
                800
            })
            .await;
        }
    });
    let current = status.read().clone();
    let progress_milli = current.progress_milli.min(1_000);
    rsx! {
        div { class: "editor-export-control",
            if current.state == "running" {
                button { class: "editor-export-start", disabled: true, "Exporting…" }
            } else if current.state == "busy_other" {
                button { class: "editor-export-start", disabled: true, "Export busy" }
            } else {
                button {
                    class: "editor-export-start",
                    onclick: move |_| async move {
                        error.set(String::new());
                        dismissed_failure.set(String::new());
                        match serde_wasm_bindgen::from_value::<EditorExportResp>(
                            invoke("start_editor_export", JsValue::UNDEFINED).await,
                        ) {
                            Ok(EditorExportResp { ok: true, data: Some(next), .. }) => {
                                set_editor_export_interaction_locked(next.state == "running");
                                show_completion.set(next.state == "running");
                                status.set(next);
                            },
                            Ok(response) => error.set(response.error.unwrap_or_else(|| String::from("Could not start export."))),
                            Err(_) => error.set(String::from("Unexpected export response.")),
                        }
                    },
                    "Export"
                }
            }
        }
        if current.state == "running" {
            div {
                class: "editor-export-modal-layer",
                role: "dialog",
                aria_modal: "true",
                aria_labelledby: "editor-export-title",
                aria_describedby: "editor-export-reminder",
                div { class: "editor-export-modal-backdrop", aria_hidden: "true" }
                section { class: "editor-export-modal",
                    div { class: "editor-export-spinner", aria_hidden: "true" }
                    h2 { id: "editor-export-title", "Exporting video" }
                    p {
                        id: "editor-export-reminder",
                        "Keep Kelios open. Please wait while we finish exporting your video."
                    }
                    div {
                        class: "editor-export-modal-progress",
                        role: "progressbar",
                        aria_label: "Export progress",
                        aria_valuemin: "0",
                        aria_valuemax: "100",
                        aria_valuenow: "{progress_milli / 10}",
                        span { style: "--export-progress: {progress_milli as f64 / 10.0}%" }
                    }
                    strong { "{progress_milli / 10}%" }
                    button {
                        class: "secondary editor-export-modal-cancel",
                        onclick: move |_| async move {
                            let response = serde_wasm_bindgen::from_value::<Ack>(
                                invoke("cancel_editor_export", JsValue::UNDEFINED).await,
                            );
                            if let Ok(response) = response && !response.ok {
                                error.set(response.error.unwrap_or_else(|| String::from("Could not cancel export.")));
                            }
                        },
                        "Cancel export"
                    }
                }
            }
        }
        if current.state == "completed" && show_completion() {
            div {
                class: "editor-export-modal-layer",
                role: "dialog",
                aria_modal: "true",
                aria_labelledby: "editor-export-complete-title",
                aria_describedby: "editor-export-complete-message",
                div { class: "editor-export-modal-backdrop", aria_hidden: "true" }
                section { class: "editor-export-modal",
                    h2 { id: "editor-export-complete-title", "Export complete" }
                    p { id: "editor-export-complete-message", "Your video is ready." }
                    div { class: "editor-export-modal-actions",
                        button {
                            class: "secondary",
                            onclick: move |_| show_completion.set(false),
                            "Done"
                        }
                        button {
                            onclick: {
                                let destination = current.destination.clone().unwrap_or_default();
                                move |_| {
                                    let destination = destination.clone();
                                    show_completion.set(false);
                                    async move {
                                        if let Ok(args) = serde_wasm_bindgen::to_value(&PathArgs { path: destination }) {
                                            let _ = invoke("reveal_recording", args).await;
                                        }
                                    }
                                }
                            },
                            "Show file"
                        }
                    }
                }
            }
        }
        if (current.state == "failed"
            && current.destination.as_deref().unwrap_or_default() != dismissed_failure())
            || !error.read().is_empty()
        {
            super::editor_window::AlertModal {
                title: String::from("Export failed"),
                message: if !error.read().is_empty() {
                    error.read().clone()
                } else {
                    current.error.unwrap_or_else(|| String::from("The export failed."))
                },
                on_close: move |_| {
                    error.set(String::new());
                    dismissed_failure.set(current.destination.clone().unwrap_or_default());
                }
            }
        }
    }
}
