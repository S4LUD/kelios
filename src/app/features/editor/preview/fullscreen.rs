use super::*;

pub(super) fn toggle_editor_preview_fullscreen(mut preview_fullscreen: Signal<bool>) {
    let transition = capture_editor_layout_transition("#editor-video-preview");
    preview_fullscreen.set(!preview_fullscreen());
    animate_editor_layout_transition(transition);
    spawn(async move {
        next_animation_frame().await;
        if let Some(element) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("editor-video-preview"))
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = element.focus();
        }
    });
}

#[component]
pub(super) fn PreviewFullscreenControls(
    preview_fullscreen: Signal<bool>,
    timeline_seconds: f64,
    project_duration: f64,
    has_timeline_content: bool,
    playhead_seconds: Signal<f64>,
    playing: Signal<bool>,
) -> Element {
    rsx! {
    div {
        class: "editor-preview-fullscreen-controls",
        onclick: move |event| event.stop_propagation(),
        span { class: "editor-preview-fullscreen-time", "data-editor-playback-clock": "true", "data-clock-milliseconds": "false",
            {format!(
                "{} / {}",
                fmt_timeline_time(pause_readout_times(timeline_seconds,project_duration).0, false),
                fmt_timeline_time(pause_readout_times(timeline_seconds,project_duration).1, false),
            )}
        }
        input {
            class: "editor-preview-fullscreen-scrubber",
            style: format!("--settings-slider-fill: {}%;", (timeline_seconds / project_duration.max(0.001) * 100.0).clamp(0.0, 100.0)),
            r#type: "range",
            min: "0",
            max: "{project_duration.max(0.001)}",
            step: "0.001",
            value: "{timeline_seconds}",
            aria_label: "Preview position",
            oninput: move |event| {
                let Ok(target) = event.value().parse::<f64>() else {
                    return;
                };
                seek_editor_preview(
                    target - playhead_seconds(),
                    project_duration,
                    playhead_seconds,
                    playing,
                );
            }
        }
        div { class: "editor-preview-fullscreen-transport",
            button {
                class: "editor-transport-button",
                title: "Back 10 seconds",
                aria_label: "Back 10 seconds",
                disabled: !has_timeline_content,
                onclick: move |_| seek_editor_preview(
                    -10.0, project_duration, playhead_seconds, playing,
                ),
                Rewind { size: 18, stroke_width: 2 }
            }
            button {
                class: "editor-transport-button editor-transport-play",
                disabled: !has_timeline_content,
                title: if playing() { "Pause" } else { "Play" },
                aria_label: if playing() { "Pause preview" } else { "Play preview" },
                onclick: move |_| toggle_editor_preview(playing, playhead_seconds),
                if playing() {
                    Pause { class: "editor-pause-icon", size: 20, stroke_width: 2 }
                } else {
                    Play { class: "editor-play-icon", size: 20, stroke_width: 2 }
                }
            }
            button {
                class: "editor-transport-button",
                title: "Forward 10 seconds",
                aria_label: "Forward 10 seconds",
                disabled: !has_timeline_content,
                onclick: move |_| seek_editor_preview(
                    10.0, project_duration, playhead_seconds, playing,
                ),
                FastForward { size: 18, stroke_width: 2 }
            }
        }
        button {
            class: "editor-preview-fullscreen-toggle",
            title: "Exit fullscreen preview",
            aria_label: "Exit fullscreen preview",
            aria_pressed: "true",
            onclick: move |_| toggle_editor_preview_fullscreen(preview_fullscreen),
            Minimize2 { size: 19, stroke_width: 2 }
        }
    }
    }
}
