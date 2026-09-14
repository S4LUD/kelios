use super::*;

#[component]
pub(super) fn RecorderOverview(
    recording: bool,
    paused: bool,
    recording_fps: u32,
    elapsed: String,
    encoded: u64,
    dropped: u64,
    zoom_scale: f32,
    zoom_preset: String,
    zoom_active: bool,
    platform: Signal<String>,
    busy: Signal<bool>,
    capture_target: Signal<String>,
    on_start: EventHandler<()>,
    on_toggle_pause: EventHandler<()>,
    on_stop: EventHandler<()>,
) -> Element {
    rsx! {
        if recording {
            header {
                class: "header recorder-status-bar",
                span {
                    class: "badge live",
                    {if paused {
                        String::from("PAUSED")
                    } else {
                        format!("REC · {recording_fps} FPS")
                    }}
                }
            }
        }
         section {
            class: if recording { "hero live" } else { "hero" },
            div {
                class: "hero-text",
                if paused {
                    h2 { "Recording paused" }
                } else if recording {
                    h2 { "Recording in progress" }
                } else {
                    h2 { "Ready to record" }
                }
                p { class: "hero-sub",
                    {if paused {
                        format!("Paused at {elapsed}")
                    } else if recording {
                        format!("Capturing your screen · {elapsed} elapsed")
                    } else {
                        String::from("Capture your screen, audio, camera, and cursor-focused zoom.")
                    }}
                }
            }
            div {
                class: "actions",
                button {
                    class: if recording { "primary hidden" } else { "primary" },
                    disabled: busy() || recording || capture_target.read().is_empty(),
                    onclick: move |_| on_start.call(()),
                    "Start recording"
                }
                button {
                    class: if recording { "secondary" } else { "secondary hidden" },
                    disabled: busy() || !recording,
                    onclick: move |_| on_toggle_pause.call(()),
                    {if paused { "Resume recording" } else { "Pause recording" }}
                }
                button {
                    class: if recording { "danger" } else { "danger hidden" },
                    disabled: busy() || !recording,
                    onclick: move |_| on_stop.call(()),
                    "Stop recording"
                }
            }
        }
         p { class: "hint",
            span { class: "hint-title", "Keyboard shortcuts" }
            if platform.read().as_str() == "macos" {
                "During recording: "
                b { "F6" } " → 1.5×, " b { "F7" } " → 2.5×, " b { "⇧F8" } " → 4×. "
                "Hold fn if your Mac uses the function keys for system controls. Press the active shortcut again to reset zoom. Auto uses your display refresh rate."
            } else {
                "During recording: "
                b { "F6" } " → 1.5×, " b { "F7" } " → 2.5×, " b { "Shift+F8" } " → 4×. "
                "Press the active shortcut again to reset zoom. Auto uses your display refresh rate."
            }
        }
         div {
            class: "stats",
            div { class: "stat s-sky", span { class: "label", "Elapsed" } span { class: "value", "{elapsed}" } }
            div { class: "stat s-grape", span { class: "label", "Frames" } span { class: "value", "{encoded}" } }
            div { class: "stat s-peach", span { class: "label", "Dropped" }
                span { class: if dropped == 0 { "value good" } else { "value bad" }, "{dropped}" } }
            div { class: "stat s-sunny", span { class: "label", "Zoom" }
                span { class: if zoom_active { "value zoom" } else { "value" },
                    "{zoom_scale:.2}× {zoom_preset}" } }
        }


    }
}
