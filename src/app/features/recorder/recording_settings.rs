use super::*;
use super::recorder_modes::select_recording_area;

#[component]
pub(super) fn RecordingSettings(
    recording: bool,
    dev_recording_access: bool,
    busy: Signal<bool>,
    error: Signal<String>,
    actions: RecorderActionState,
    capture_targets: Signal<Vec<CaptureTargetInfo>>,
    capture_target: Signal<String>,
    capture_region: Signal<Option<CaptureRegionSelection>>,
    workspace: Signal<String>,
    on_open_source_picker: EventHandler<String>,
) -> Element {
    let mut settings_workspace = workspace;

    rsx! {
        section { class: "recorder-target-bar",
            button {
                class: "recorder-target-trigger",
                disabled: busy() || (recording && !dev_recording_access),
                onclick: move |_| {
                    if capture_region.read().is_some() {
                        select_recording_area(
                            recording,
                            capture_targets,
                            capture_target,
                            capture_region,
                            busy,
                            error,
                            actions,
                            dev_recording_access,
                        );
                        return;
                    }
                    let kind = capture_targets.read().iter()
                        .find(|target| target.id == *capture_target.read())
                        .map(|target| target.kind.clone())
                        .unwrap_or_else(|| String::from("display"));
                    on_open_source_picker.call(kind);
                },
                if capture_region.read().is_some() {
                    Scan { size: 22, stroke_width: 2 }
                } else {
                    Monitor { size: 22, stroke_width: 2 }
                }
                span {
                    if let Some(region) = capture_region.read().as_ref() {
                        {format!("Area · {}×{}", region.width, region.height)}
                    } else {
                        {capture_targets.read().iter()
                            .find(|target| target.id == *capture_target.read())
                            .map(|target| target.name.clone())
                            .unwrap_or_else(|| String::from("Choose a source"))}
                    }
                }
                ChevronDown { size: 17, stroke_width: 2 }
            }
            div { class: "recorder-destination-actions",
                InvisibleNotesUtility { workspace }
                LiveTranscriptUtility { workspace }
                button {
                    aria_label: "Open teleprompter",
                    title: "Open teleprompter",
                    onclick: move |_| settings_workspace.set(String::from("teleprompter")),
                    Captions { size: 22, stroke_width: 2 }
                }
                button {
                    aria_label: "Open settings",
                    title: "Open settings",
                    onclick: move |_| settings_workspace.set(String::from("settings")),
                    Settings { size: 22, stroke_width: 2 }
                }
                super::dev_recording_settings::DevControlsButton { workspace }
            }
        }
    }
}
