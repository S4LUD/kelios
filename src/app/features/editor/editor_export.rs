use super::*;

fn set_editor_export_interaction_locked(locked: bool) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Ok(elements) = document.query_selector_all(
        ".editor-project-navigation, .editor-main > :not(.editor-window-header)",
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
    let mut show_quality_picker = use_signal(|| false);
    let mut selected_quality = use_signal(|| String::from("high"));
    let mut export_starting = use_signal(|| false);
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
                button { class: "app-primary-action editor-export-start", disabled: true, "Exporting…" }
            } else if current.state == "busy_other" {
                button { class: "app-primary-action editor-export-start", disabled: true, "Export busy" }
            } else {
                button {
                    class: "app-primary-action editor-export-start",
                    disabled: export_starting(),
                    onclick: move |_| show_quality_picker.set(true),
                    "Export"
                }
            }
        }
        if show_quality_picker() {
            div {
                class: "editor-export-modal-layer",
                role: "dialog",
                aria_modal: "true",
                aria_labelledby: "editor-export-quality-title",
                aria_describedby: "editor-export-quality-description",
                div { class: "editor-export-modal-backdrop", aria_hidden: "true" }
                section { class: "editor-export-modal editor-export-quality-modal",
                    div { class: "editor-export-quality-heading",
                        h2 { id: "editor-export-quality-title", "Choose export quality" }
                        p {
                            id: "editor-export-quality-description",
                            "Export renders your edits into a new H.264 video. Bitrate and file size may differ from the recording. Canvas adds space around the selected video resolution, so final dimensions may be larger."
                        }
                    }
                    div { class: "editor-export-quality-options", role: "group", aria_label: "Export quality",
                        button {
                            class: if selected_quality() == "standard" { "editor-export-quality-option selected" } else { "editor-export-quality-option" },
                            aria_pressed: selected_quality() == "standard",
                            onclick: move |_| selected_quality.set(String::from("standard")),
                            span { class: "editor-export-quality-copy",
                                strong { "Standard" }
                                small { "Video up to 720p · Smaller file" }
                            }
                            span { class: "editor-export-quality-check", aria_hidden: "true" }
                        }
                        button {
                            class: if selected_quality() == "high" { "editor-export-quality-option selected" } else { "editor-export-quality-option" },
                            aria_pressed: selected_quality() == "high",
                            onclick: move |_| selected_quality.set(String::from("high")),
                            span { class: "editor-export-quality-copy",
                                span { class: "editor-export-quality-title-row",
                                    strong { "High" }
                                    em { "Recommended" }
                                }
                                small { "Video up to 1080p · Crisp, balanced output" }
                            }
                            span { class: "editor-export-quality-check", aria_hidden: "true" }
                        }
                        button {
                            class: if selected_quality() == "original" { "editor-export-quality-option selected" } else { "editor-export-quality-option" },
                            aria_pressed: selected_quality() == "original",
                            onclick: move |_| selected_quality.set(String::from("original")),
                            span { class: "editor-export-quality-copy",
                                strong { "Source resolution" }
                                small { "No downscaling · Lossless video copy when possible" }
                            }
                            span { class: "editor-export-quality-check", aria_hidden: "true" }
                        }
                    }
                    div { class: "editor-export-modal-actions editor-export-quality-actions",
                        button {
                            class: "secondary",
                            disabled: export_starting(),
                            onclick: move |_| show_quality_picker.set(false),
                            "Cancel"
                        }
                        button {
                            disabled: export_starting(),
                            onclick: move |_| async move {
                                export_starting.set(true);
                                editor_commands::flush_editor_edits().await;
                                error.set(String::new());
                                dismissed_failure.set(String::new());
                                let Ok(args) = serde_wasm_bindgen::to_value(&EditorExportArgs {
                                    quality: selected_quality(),
                                }) else {
                                    export_starting.set(false);
                                    error.set(String::from("Could not prepare export settings."));
                                    return;
                                };
                                let response = serde_wasm_bindgen::from_value::<EditorExportResp>(
                                    invoke("start_editor_export", args).await,
                                );
                                export_starting.set(false);
                                show_quality_picker.set(false);
                                match response {
                                    Ok(EditorExportResp { ok: true, data: Some(next), .. }) => {
                                        set_editor_export_interaction_locked(next.state == "running");
                                        show_completion.set(next.state == "running");
                                        status.set(next);
                                    },
                                    Ok(response) => error.set(response.error.unwrap_or_else(|| String::from("Could not start export."))),
                                    Err(_) => error.set(String::from("Unexpected export response.")),
                                }
                            },
                            if export_starting() { "Opening…" } else { "Continue" }
                        }
                    }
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
