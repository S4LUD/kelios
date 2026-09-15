use super::preferences::PreferenceSignals;
use super::*;

#[component]
pub(super) fn RecorderScreen(
    workspace: Signal<String>,
    status: Signal<StatusInfo>,
    platform: Signal<String>,
    done: Signal<Option<RecordingDone>>,
    error: Signal<String>,
    busy: Signal<bool>,
    capture_targets: Signal<Vec<CaptureTargetInfo>>,
    capture_target: Signal<String>,
    source_picker_open: Signal<bool>,
    saved_path: Signal<String>,
    preferences: PreferenceSignals,
    on_open_source_picker: EventHandler<()>,
) -> Element {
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
    rsx! {
        main { class: "container recorder-workspace",
            RecorderRail { workspace, error }
            RecorderOverview {
                recording: current.recording,
                paused: current.paused,
                recording_fps: current.fps,
                elapsed: fmt_duration(current.elapsed_ms),
                encoded: current.frames_encoded,
                dropped: current.frames_dropped,
                zoom_scale: current.zoom_scale,
                zoom_preset: current.zoom_preset,
                zoom_active: current.zoom_active,
                platform,
                busy,
                capture_target,
                on_start: move |_| start_recording(actions),
            }
            RecordingSettings { recording: current.recording, busy, capture_targets, capture_target, source_picker_open, on_open_source_picker }
            if !error.read().is_empty() { p { class: "error", "{error}" } }
            if let Some(info) = done.read().as_ref() {
                RecordingToast { info: info.clone(), done, saved_path, workspace, error }
            }
        }
    }
}
