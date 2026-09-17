use super::preferences::PreferenceSignals;
use super::*;

#[component]
pub(super) fn RecorderScreen(
    workspace: Signal<String>,
    status: Signal<StatusInfo>,
    done: Signal<Option<RecordingDone>>,
    error: Signal<String>,
    busy: Signal<bool>,
    capture_targets: Signal<Vec<CaptureTargetInfo>>,
    capture_target: Signal<String>,
    camera_devices: Signal<Vec<CameraDevice>>,
    microphone_devices: Signal<Vec<AudioDevice>>,
    saved_path: Signal<String>,
    preferences: PreferenceSignals,
    on_open_source_picker: EventHandler<String>,
    on_open_projects: EventHandler<()>,
) -> Element {
    let mut wip_notice = use_signal(String::new);
    let mut alert_closing = use_signal(|| false);
    let actions = RecorderActionState {
        busy,
        error,
        done,
        format: preferences.format,
        fps: preferences.fps,
        capture_target,
        mic: preferences.mic,
        system: preferences.system,
        mic_device: preferences.mic_device,
        system_device: preferences.system_device,
        camera_device: preferences.camera,
        mic_gain: preferences.mic_gain,
        system_gain: preferences.system_gain,
        voice_processing: preferences.voice_processing,
        corner: preferences.camera_corner,
        separate_media: preferences.separate_media,
        live_preview: preferences.live_preview,
        countdown_seconds: preferences.countdown_seconds,
        saved_path,
    };
    let current = status.read().clone();
    let mode_picker = on_open_source_picker.clone();
    let target_picker = on_open_source_picker;
    rsx! {
        main { class: "recorder-home",
            RecorderOverview {
                recording: current.recording,
                paused: current.paused,
                recording_fps: current.fps,
                elapsed: fmt_duration(current.elapsed_ms),
                busy,
                capture_target,
                on_start: move |_| start_recording(actions),
                on_wip: move |message: String| {
                    alert_closing.set(false);
                    wip_notice.set(message);
                },
            }
            RecorderModeBar {
                capture_targets,
                capture_target,
                camera_devices,
                microphone_devices,
                camera_device: preferences.camera,
                microphone_device: preferences.mic_device,
                microphone_enabled: preferences.mic,
                status,
                busy,
                error,
                on_open_source_picker: mode_picker,
                on_wip: move |message: String| {
                    alert_closing.set(false);
                    wip_notice.set(message);
                },
            }
            RecorderStats {
                elapsed: fmt_duration(current.elapsed_ms),
                encoded: current.frames_encoded,
                dropped: current.frames_dropped,
                zoom_scale: current.zoom_scale,
                zoom_active: current.zoom_active,
            }
            RecordingSettings { recording: current.recording, busy, capture_targets, capture_target, workspace, on_open_source_picker: target_picker, on_open_projects }
            if !wip_notice.read().is_empty() {
                div { class: if alert_closing() { "recorder-alert closing" } else { "recorder-alert" }, role: "status",
                    span { class: "recorder-alert-badge", "WIP" }
                    span { "{wip_notice}" }
                    button {
                        aria_label: "Dismiss",
                        onclick: move |_| {
                            if alert_closing() {
                                return;
                            }
                            alert_closing.set(true);
                            spawn(async move {
                                sleep_ms(160).await;
                                wip_notice.set(String::new());
                                alert_closing.set(false);
                            });
                        },
                        X { size: 14, stroke_width: 2 }
                    }
                }
            }
            if !error.read().is_empty() { p { class: "error", "{error}" } }
            if let Some(info) = done.read().as_ref() {
                RecordingToast { info: info.clone(), done, saved_path, workspace, error }
            }
        }
    }
}
