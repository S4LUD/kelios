use super::preferences::PreferenceSignals;
use super::*;

#[component]
pub(super) fn RecorderScreen(
    workspace: Signal<String>,
    transition: Signal<WorkspaceTransition>,
    initial_editor_session: Signal<Option<EditorSessionInfo>>,
    status: Signal<StatusInfo>,
    done: Signal<Option<RecordingDone>>,
    error: Signal<String>,
    busy: Signal<bool>,
    capture_targets: Signal<Vec<CaptureTargetInfo>>,
    capture_target: Signal<String>,
    capture_region: Signal<Option<CaptureRegionSelection>>,
    camera_devices: Signal<Vec<CameraDevice>>,
    microphone_devices: Signal<Vec<AudioDevice>>,
    saved_path: Signal<String>,
    preferences: PreferenceSignals,
    on_open_source_picker: EventHandler<String>,
    dev_recording_access: bool,
) -> Element {
    let mut error = error;
    let actions = RecorderActionState {
        busy,
        error,
        done,
        format: preferences.format,
        fps: preferences.fps,
        capture_target,
        capture_region,
        mic: preferences.mic,
        system: preferences.system,
        mic_device: preferences.mic_device,
        system_device: preferences.system_device,
        camera_device: preferences.camera,
        mic_gain: preferences.mic_gain,
        system_gain: preferences.system_gain,
        voice_processing: preferences.voice_processing,
        noise_suppression: preferences.noise_suppression,
        corner: preferences.camera_corner,
        separate_media: preferences.separate_media,
        live_preview: preferences.live_preview,
        auto_zoom_enabled: preferences.auto_zoom_enabled,
        auto_zoom_intensity: preferences.auto_zoom_intensity,
        auto_zoom_motion: preferences.auto_zoom_motion,
        countdown_seconds: preferences.countdown_seconds,
        saved_path,
    };
    let current = status.read().clone();
    let mode_picker = on_open_source_picker;
    let target_picker = on_open_source_picker;
    rsx! {
        main { class: "recorder-home",
            RecorderOverview {
                recording: current.recording,
                starting: current.starting,
                saving: current.saving,
                paused: current.paused,
                recording_fps: current.fps,
                elapsed: fmt_duration(current.elapsed_ms),
                busy,
                capture_target,
                on_start: move |_| start_recording(actions),
            }
            RecorderModeBar {
                dev_recording_access,
                capture_targets,
                capture_target,
                capture_region,
                camera_devices,
                microphone_devices,
                camera_device: preferences.camera,
                microphone_device: preferences.mic_device,
                microphone_enabled: preferences.mic,
                status,
                busy,
                error,
                actions,
                on_open_source_picker: mode_picker,
            }
            RecorderStats {
                elapsed: fmt_duration(current.elapsed_ms),
                encoded: current.frames_encoded,
                dropped: current.frames_dropped,
                zoom_scale: current.zoom_scale,
                zoom_active: current.zoom_active,
            }
            RecordingSettings { recording: current.recording, dev_recording_access, busy, error, actions, capture_targets, capture_target, capture_region, workspace, on_open_source_picker: target_picker }
            if !error.read().is_empty() { ErrorToast { message: error(), on_close: move |_| error.set(String::new()) } }
            if let Some(info) = done.read().as_ref() {
                RecordingToast { info: info.clone(), done, saved_path, workspace, transition, initial_editor_session, error }
            }
        }
    }
}
