use super::*;

#[component]
pub(super) fn RecordingSettings(
    recording: bool,
    busy: Signal<bool>,
    capture_targets: Signal<Vec<CaptureTargetInfo>>,
    capture_target: Signal<String>,
    workspace: Signal<String>,
    on_open_source_picker: EventHandler<String>,
    on_open_projects: EventHandler<()>,
) -> Element {
    let mut settings_workspace = workspace;

    rsx! {
        section { class: "recorder-target-bar",
            button {
                class: "recorder-target-trigger",
                disabled: busy() || recording,
                onclick: move |_| {
                    let kind = capture_targets.read().iter()
                        .find(|target| target.id == *capture_target.read())
                        .map(|target| target.kind.clone())
                        .unwrap_or_else(|| String::from("display"));
                    on_open_source_picker.call(kind);
                },
                Monitor { size: 22, stroke_width: 2 }
                span {
                    {capture_targets.read().iter()
                        .find(|target| target.id == *capture_target.read())
                        .map(|target| target.name.clone())
                        .unwrap_or_else(|| String::from("Choose a source"))}
                }
                ChevronDown { size: 17, stroke_width: 2 }
            }
            div { class: "recorder-destination-actions",
                button {
                    aria_label: "Open projects",
                    title: "Projects",
                    disabled: busy() || recording,
                    onclick: move |_| on_open_projects.call(()),
                    Clapperboard { size: 22, stroke_width: 2 }
                }
                button {
                    aria_label: "Open settings",
                    title: "Open settings",
                    onclick: move |_| settings_workspace.set(String::from("settings")),
                    Settings { size: 22, stroke_width: 2 }
                }
            }
        }
    }
}
