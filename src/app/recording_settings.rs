use super::*;

#[component]
pub(super) fn RecordingSettings(
    recording: bool,
    busy: Signal<bool>,
    capture_targets: Signal<Vec<CaptureTargetInfo>>,
    capture_target: Signal<String>,
    source_picker_open: Signal<bool>,
    format: Signal<String>,
    fps: Signal<String>,
    separate_media: Signal<bool>,
    live_preview: Signal<bool>,
    on_open_source_picker: EventHandler<()>,
) -> Element {
    let mut capture_target = capture_target;
    let mut source_picker_open = source_picker_open;
    let mut format = format;
    let mut fps = fps;
    let mut separate_media = separate_media;
    let mut live_preview = live_preview;

    rsx! {
        section {
            class: "settings-panel",
            div {
                class: "panel-heading",
                h3 { "Recording" }
                p { "Capture source, video format, frame rate, and zoom behavior" }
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
        div {
            class: "format-row",
            span { class: "format-label", "Output format" }
            div {
                class: "segmented",
                button {
                    class: if format.read().as_str() == "mp4" { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| format.set(String::from("mp4")),
                    "MP4"
                }
                button {
                    class: if format.read().as_str() == "mkv" { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| format.set(String::from("mkv")),
                    "MKV"
                }
            }
        }
         div {
            class: "format-row",
            span { class: "format-label", "Frame rate" }
            div {
                class: "segmented",
                button {
                    class: if fps.read().as_str() == "auto" { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| fps.set(String::from("auto")),
                    "Auto"
                }
                button {
                    class: if fps.read().as_str() == "24" { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| fps.set(String::from("24")),
                    "24"
                }
                button {
                    class: if fps.read().as_str() == "30" { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| fps.set(String::from("30")),
                    "30"
                }
                button {
                    class: if fps.read().as_str() == "60" { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| fps.set(String::from("60")),
                    "60"
                }
            }
        }
        div {
            class: "format-row separate-media-row",
            div {
                class: "setting-copy",
                span { class: "format-label", "Save separate media tracks" }
                span {
                    class: "setting-note setting-note-wrap",
                    "Recommended for editing. Off saves one combined video; On preserves screen, camera, microphone, and system audio as separate synchronized tracks."
                }
            }
            div {
                class: "segmented",
                button {
                    class: if *separate_media.read() { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| separate_media.set(true),
                    "On"
                }
                button {
                    class: if !*separate_media.read() { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| separate_media.set(false),
                    "Off"
                }
            }
        }
        div {
            class: "format-row",
            div {
                class: "setting-copy",
                span { class: "format-label", "Live recording preview" }
                span {
                    class: "setting-note setting-note-wrap",
                    "Show the draggable monitor while recording. Turning it off reduces preview rendering work but does not change the saved recording."
                }
            }
            div {
                class: "segmented",
                button {
                    class: if *live_preview.read() { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| live_preview.set(true),
                    "On"
                }
                button {
                    class: if !*live_preview.read() { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| live_preview.set(false),
                    "Off"
                }
            }
        }
         }


    }
}
