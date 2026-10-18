use super::*;

#[component]
pub(super) fn RecorderOverview(
    recording: bool,
    starting: bool,
    saving: bool,
    paused: bool,
    recording_fps: u32,
    elapsed: String,
    busy: Signal<bool>,
    capture_target: Signal<String>,
    on_start: EventHandler<()>,
) -> Element {
    let heading = recorder_heading(recording, starting, saving, paused);
    rsx! {
        section { class: if recording { "recorder-hero live" } else { "recorder-hero" },
            button {
                class: "recorder-start-orb",
                aria_label: "Start recording",
                disabled: busy() || starting || recording || saving || capture_target.read().is_empty(),
                onclick: move |_| on_start.call(()),
                span { class: "recorder-orb-ring", span { class: "recorder-orb-core" } }
            }
            h1 {
                key: "{heading}",
                class: if starting || recording || saving { "recorder-live-label" } else { "" },
                "{heading}"
            }
            if starting && !recording {
                p { key: "{heading}", class: "recorder-live-label", role: "status", "Preparing recording…" }
            } else if saving && !recording {
                p { key: "{heading}", class: "recorder-live-label", role: "status", "Finishing video and processing audio…" }
            } else if paused {
                p { key: "{heading}", class: "recorder-live-label", "Paused at {elapsed}" }
            } else if recording {
                p { key: "{heading}", class: "recorder-live-label", "{recording_fps} FPS · {elapsed}" }
            } else if capture_target.read().is_empty() {
                p { "Choose a display or window below" }
            }
        }
    }
}

fn recorder_heading(recording: bool, starting: bool, saving: bool, paused: bool) -> &'static str {
    if recording {
        if paused {
            "Recording paused"
        } else {
            "Recording in progress"
        }
    } else if starting {
        "Starting recording…"
    } else if saving {
        "Saving recording"
    } else {
        "Start recording"
    }
}

#[cfg(test)]
mod activity_tests {
    use super::*;

    #[test]
    fn recorder_headings_follow_the_recording_lifecycle() {
        assert_eq!(
            recorder_heading(false, false, false, false),
            "Start recording"
        );
        assert_eq!(
            recorder_heading(false, true, false, false),
            "Starting recording…"
        );
        assert_eq!(
            recorder_heading(true, false, false, false),
            "Recording in progress"
        );
        assert_eq!(
            recorder_heading(true, false, false, true),
            "Recording paused"
        );
        assert_eq!(
            recorder_heading(false, false, true, false),
            "Saving recording"
        );
        // Active capture wins over stale/inconsistent transitional flags.
        assert_eq!(
            recorder_heading(true, true, true, false),
            "Recording in progress"
        );
        assert_eq!(
            recorder_heading(false, true, true, false),
            "Starting recording…"
        );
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
