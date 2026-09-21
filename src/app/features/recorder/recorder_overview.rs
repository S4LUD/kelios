use super::*;

#[component]
pub(super) fn RecorderOverview(
    recording: bool,
    paused: bool,
    recording_fps: u32,
    elapsed: String,
    busy: Signal<bool>,
    capture_target: Signal<String>,
    on_start: EventHandler<()>,
    on_wip: EventHandler<String>,
) -> Element {
    rsx! {
        section { class: if recording { "recorder-hero live" } else { "recorder-hero" },
            button {
                class: "recorder-start-orb",
                aria_label: "Start recording",
                disabled: busy() || recording || capture_target.read().is_empty(),
                onclick: move |_| on_start.call(()),
                span { class: "recorder-orb-ring", span { class: "recorder-orb-core" } }
            }
            h1 {
                {if paused { "Recording paused" } else if recording { "Recording in progress" } else { "Start recording" }}
            }
            if !recording {
                button {
                    class: "recorder-shortcut-wip",
                    title: "Recording hotkey is currently WIP",
                    onclick: move |_| on_wip.call(String::from("The F6 recording hotkey is currently WIP.")),
                    "F6"
                }
            }
            if paused {
                p { "Paused at {elapsed}" }
            } else if recording {
                p { "{recording_fps} FPS · {elapsed}" }
            } else if capture_target.read().is_empty() {
                p { "Choose a display or window below" }
            }
        }
    }
}

#[component]
pub(super) fn RecorderStats(
    elapsed: String,
    encoded: u64,
    dropped: u64,
    zoom_scale: f32,
    zoom_active: bool,
) -> Element {
    rsx! {
        div { class: "recorder-stats",
            div { span { class: "value", "{elapsed}" } span { class: "label", "Elapsed" } }
            div { span { class: "value", "{encoded}" } span { class: "label", "Frames" } }
            div { span { class: if dropped == 0 { "value" } else { "value warning" }, "{dropped}" } span { class: "label", "Dropped" } }
            div { span { class: if zoom_active { "value active" } else { "value" }, "{zoom_scale:.2}×" } span { class: "label", "Zoom" } }
        }
    }
}
