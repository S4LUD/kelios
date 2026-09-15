use super::*;

#[component]
pub(super) fn RecordingSettings(
    recording: bool,
    busy: Signal<bool>,
    capture_targets: Signal<Vec<CaptureTargetInfo>>,
    capture_target: Signal<String>,
    source_picker_open: Signal<bool>,
    on_open_source_picker: EventHandler<()>,
) -> Element {
    let mut capture_target = capture_target;
    let mut source_picker_open = source_picker_open;

    rsx! {
        section {
            class: "settings-panel",
            div {
                class: "panel-heading",
                h3 { "Recording" }
                p { "Choose what to capture" }
            }
        div {
            class: "format-row capture-target-row",
            div {
                class: "setting-copy",
                span { class: "format-label", "Capture target" }
                span { class: "setting-note", "Display or application window" }
            }
            div {
                class: "capture-target-controls",
                button {
                    class: "source-picker-trigger",
                    disabled: busy() || recording,
                    onclick: move |_| on_open_source_picker.call(()),
                    span { class: "source-picker-trigger-copy",
                        b {
                            {capture_targets.read().iter()
                                .find(|target| target.id == *capture_target.read())
                                .map(|target| target.name.clone())
                                .unwrap_or_else(|| String::from("Choose a source"))}
                        }
                        small { "Click to see displays and windows" }
                    }
                    ChevronDown {
                        class: "source-picker-chevron",
                        size: 16,
                        stroke_width: 2
                    }
                }
            }
        }
         if source_picker_open() {
            div {
                class: "source-picker-backdrop",
                onclick: move |_| source_picker_open.set(false),
                div {
                    class: "source-picker-dialog",
                    onclick: move |event| event.stop_propagation(),
                    div { class: "source-picker-header",
                        div {
                            h3 { "Choose what to record" }
                            p { "Select a display or an application window" }
                        }
                        button {
                            class: "source-picker-close",
                            aria_label: "Close source picker",
                            onclick: move |_| source_picker_open.set(false),
                            X { class: "source-picker-close-icon", size: 16, stroke_width: 2 }
                        }
                    }
                    div { class: "source-picker-grid",
                        for target in capture_targets.read().iter() {
                            button {
                                key: "{target.id}",
                                class: if target.id == *capture_target.read() {
                                    "source-card selected"
                                } else {
                                    "source-card"
                                },
                                onclick: {
                                    let id = target.id.clone();
                                    move |_| {
                                        capture_target.set(id.clone());
                                        source_picker_open.set(false);
                                    }
                                },
                                div { class: "source-card-preview",
                                    canvas {
                                        id: capture_preview_canvas_id(&target.id),
                                        width: "320",
                                        height: "180"
                                    }
                                    span { class: "source-card-loading", "Loading preview…" }
                                }
                                span { class: "source-card-name", "{target.name}" }
                                span { class: "source-card-meta",
                                    {if target.kind == "display" {
                                        format!("Display · {}×{}", target.width, target.height)
                                    } else {
                                        String::from("Application window")
                                    }}
                                }
                            }
                        }
                    }
                }
            }
        }
        }
    }
}
