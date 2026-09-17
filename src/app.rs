#![allow(non_snake_case)]

use dioxus::prelude::*;
use kelios_project::{
    AnnotationDocument, AnnotationPoint, AnnotationScene, AnnotationStroke, AnnotationTool,
    AssetKind, AudioWaveform, EditOperation, ProjectManifest, TimelineClip, TrackKind, VisualMask,
};
use lucide_dioxus::{
    AppWindow, ArrowLeft, ArrowUpRight, AudioLines, BrushCleaning, Camera, CameraOff, Captions,
    ChevronDown, ChevronUp, Circle, Clapperboard, Ellipsis, FastForward, Highlighter, Image,
    Maximize2, Mic, MicOff, Minus, Monitor, Pause, Pencil, Play, Plus, RectangleHorizontal, Redo2,
    Rewind, Scan, Scissors, Settings, Sparkles, Square, Trash, Undo2, Video, Volume2, VolumeX, X,
};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__TAURI__", "core"])]
    async fn invoke(cmd: &str, args: JsValue) -> JsValue;

    #[wasm_bindgen(
        js_namespace = ["window", "__TAURI__", "core"],
        js_name = convertFileSrc
    )]
    fn convert_file_src(path: &str) -> String;
}

mod annotation_overlay;
mod annotation_toolbar;
mod audio_settings;
mod brand_logo;
mod camera_settings;
mod editor_annotations;
mod editor_camera_playback;
mod editor_commands;
mod editor_export;
mod editor_playback;
mod editor_preview;
mod editor_timeline;
mod editor_timeline_support;
mod editor_timeline_tracks;
mod editor_video_slot;
mod editor_window;
mod formatting;
mod models;
mod preferences;
mod preview_canvas;
mod project_picker;
mod recorder_actions;
mod recorder_modes;
mod recorder_overview;
mod recorder_screen;
mod recording_controls;
mod recording_settings;
mod recording_toast;
mod runtime;
mod settings_screen;
mod settings_select;
mod source_picker;
mod window_chrome;
use audio_settings::AudioSettings;
use brand_logo::KeliosLogo;
use camera_settings::CameraSettings;
use editor_commands::*;
use editor_export::EditorExportControl;
use editor_playback::*;
use editor_preview::EditorPreview;
use editor_timeline::TimelineView;
use editor_video_slot::EditorVideoSlot;
use editor_window::EditorWindow;
use formatting::*;
use models::*;
use preferences::{PreferenceSignals, PreferencesLoader};
use preview_canvas::{
    CameraFrameArgs, CapturePreviewArgs, blit_capture_preview, blit_rgba_frame,
    capture_preview_canvas_id,
};
use project_picker::{ProjectPicker, open_project_picker};
use recorder_actions::{RecorderActionState, start_recording};
use recorder_modes::RecorderModeBar;
use recorder_overview::{RecorderOverview, RecorderStats};
use recorder_screen::RecorderScreen;
use recording_controls::{CameraControlsMenu, MicrophoneControlsMenu, RecordingControls};
use recording_settings::RecordingSettings;
use recording_toast::RecordingToast;
use runtime::{
    Stylesheets, apply_theme_preference, next_animation_frame, set_cursor_suppressed, sleep_ms,
    stored_theme_preference, stored_theme_preference_override,
};
use settings_screen::SettingsScreen;
use settings_select::SettingsSelect;
use source_picker::SourcePicker;
use window_chrome::WindowChrome;

mod overlays;
use overlays::auxiliary_window;

pub fn App() -> Element {
    if let Some(window) = auxiliary_window() {
        return window;
    }
    let mut workspace = use_signal(|| String::from("recorder"));
    let theme = use_signal(stored_theme_preference);
    let mut status = use_signal(StatusInfo::default);
    let mut done = use_signal(|| None::<RecordingDone>);
    let mut error = use_signal(|| String::new());
    let busy = use_signal(|| false);
    let format = use_signal(|| String::from("mp4"));
    let fps = use_signal(|| String::from("auto"));
    let mut capture_targets = use_signal(Vec::<CaptureTargetInfo>::new);
    let mut capture_target = use_signal(String::new);
    let mut source_picker_pending = use_signal(|| false);
    let project_picker_pending = use_signal(|| false);
    let mic = use_signal(|| false);
    let system = use_signal(|| false);
    let voice_processing = use_signal(|| String::from("standard"));
    let separate_media = use_signal(|| true);
    let live_preview = use_signal(|| false);
    let countdown_seconds = use_signal(|| 3u64);
    let mut mic_devices = use_signal(Vec::<AudioDevice>::new);
    let mut sys_devices = use_signal(Vec::<AudioDevice>::new);
    // Empty string = Windows default endpoint.
    let mic_device = use_signal(String::new);
    let system_device = use_signal(String::new);
    let mic_gain = use_signal(|| 100u32);
    let system_gain = use_signal(|| 100u32);
    let mut cam_devices = use_signal(Vec::<CameraDevice>::new);
    // Empty = camera off; "__default__" = first available camera.
    let camera_sel = use_signal(String::new);
    let camera_background = use_signal(|| String::from("none"));
    let camera_background_name = use_signal(String::new);
    let camera_background_path = use_signal(String::new);
    let camera_background_busy = use_signal(|| false);
    let corner = use_signal(|| String::from("br"));
    let camera_circle = use_signal(|| true);
    let camera_size_index = use_signal(|| 1usize);
    let notifications = use_signal(|| true);
    let minimize_while_recording = use_signal(|| true);
    let mut mic_level = use_signal(|| 0.0f32);
    let mut meter_state = use_signal(String::new);
    let mut meter_failed = use_signal(|| false);
    let mut system_level = use_signal(|| 0.0f32);
    let mut system_meter_state = use_signal(String::new);
    let mut system_meter_failed = use_signal(|| false);
    let mut bubble_state = use_signal(String::new);
    let mut bubble_failed = use_signal(|| false);
    // Last saved recording path, for the toast actions.
    let mut saved_path = use_signal(String::new);
    let preferences = PreferenceSignals {
        theme,
        format,
        fps,
        separate_media,
        live_preview,
        countdown_seconds,
        mic,
        mic_device,
        mic_gain,
        voice_processing,
        system,
        system_device,
        system_gain,
        camera: camera_sel,
        camera_background,
        camera_background_name,
        camera_background_path,
        camera_corner: corner,
        camera_circle,
        camera_size_index,
        notifications,
        minimize: minimize_while_recording,
    };

    // Poll engine status twice a second.
    use_future(move || async move {
        loop {
            let raw = invoke("get_status", JsValue::UNDEFINED).await;
            if let Ok(info) = serde_wasm_bindgen::from_value::<StatusInfo>(raw) {
                if let Some(problem) = info.error.clone() {
                    error.set(format!("Recording pipeline failed: {problem}"));
                }
                status.set(info);
            }
            let completed_raw = invoke("take_completed_recording", JsValue::UNDEFINED).await;
            if let Ok(Some(info)) =
                serde_wasm_bindgen::from_value::<Option<RecordingDone>>(completed_raw)
            {
                let recording_path = info.output_path.clone();
                saved_path.set(recording_path);
                done.set(Some(info));
            }
            sleep_ms(500).await;
        }
    });

    // Refresh volatile display/window handles and titles while the app runs.
    use_future(move || async move {
        loop {
            let raw = invoke("list_capture_targets", JsValue::UNDEFINED).await;
            if let Ok(targets) = serde_wasm_bindgen::from_value::<Vec<CaptureTargetInfo>>(raw) {
                let selected = capture_target.read().clone();
                if selected.is_empty() || !targets.iter().any(|target| target.id == selected) {
                    let default_id = targets
                        .iter()
                        .find(|target| target.kind == "display" && target.primary)
                        .or_else(|| targets.iter().find(|target| target.kind == "display"))
                        .map(|target| target.id.clone())
                        .unwrap_or_default();
                    capture_target.set(default_id);
                }
                capture_targets.set(targets);
            }
            sleep_ms(2500).await;
        }
    });

    // Load audio and camera endpoints once for their source pickers.
    use_future(move || async move {
        let raw = invoke("list_audio_devices", JsValue::UNDEFINED).await;
        if let Ok(lists) = serde_wasm_bindgen::from_value::<AudioDeviceLists>(raw) {
            mic_devices.set(lists.inputs);
            sys_devices.set(lists.outputs);
        }
        let raw = invoke("list_cameras", JsValue::UNDEFINED).await;
        if let Ok(cams) = serde_wasm_bindgen::from_value::<Vec<CameraDevice>>(raw) {
            cam_devices.set(cams);
        }
    });

    let mut open_source_picker = move |kind: String| {
        if source_picker_pending() {
            return;
        }
        source_picker_pending.set(true);
        let args = serde_wasm_bindgen::to_value(&SourcePickerOpenArgs {
            kind,
            selected_id: capture_target.read().clone(),
        })
        .unwrap();
        spawn(async move {
            let opened = serde_wasm_bindgen::from_value::<Ack>(
                invoke("open_source_picker_window", args).await,
            );
            match opened {
                Ok(response) if response.ok => {}
                Ok(response) => {
                    error.set(
                        response
                            .error
                            .unwrap_or_else(|| String::from("Could not open source picker.")),
                    );
                    source_picker_pending.set(false);
                    return;
                }
                Err(_) => {
                    error.set(String::from("Could not open source picker."));
                    source_picker_pending.set(false);
                    return;
                }
            }
            loop {
                sleep_ms(100).await;
                let raw = invoke("take_source_picker_result", JsValue::UNDEFINED).await;
                let Ok(result) = serde_wasm_bindgen::from_value::<SourcePickerPoll>(raw) else {
                    continue;
                };
                if !result.completed {
                    continue;
                }
                if let Some(id) = result.selected_id {
                    capture_target.set(id);
                }
                source_picker_pending.set(false);
                break;
            }
        });
    };

    // Mic level meter plus floating-bubble ownership: the bubble
    // follows camera selection (idle and recording alike) and the corner
    // picker repositions it. Keys: "" = hidden, else device-key + corner.
    use_future(move || async move {
        loop {
            let meter_enabled = *mic.read();
            let meter_device = mic_device.read().clone();
            let meter_gain = *mic_gain.read() as f32 / 100.0;
            let meter_want = format!("{}@{}@{}", meter_enabled, meter_device, *mic_gain.read());
            if meter_state.read().as_str() != meter_want {
                let args = serde_wasm_bindgen::to_value(&MeterArgs {
                    enabled: meter_enabled,
                    device: if meter_device.is_empty() {
                        None
                    } else {
                        Some(meter_device)
                    },
                    gain: meter_gain,
                })
                .unwrap();
                match serde_wasm_bindgen::from_value::<Ack>(
                    invoke("configure_mic_meter", args).await,
                ) {
                    Ok(ack) if ack.ok => {
                        if *meter_failed.read() {
                            error.set(String::new());
                            meter_failed.set(false);
                        }
                    }
                    Ok(ack) => {
                        error.set(
                            ack.error
                                .unwrap_or_else(|| String::from("microphone meter failed")),
                        );
                        meter_failed.set(true);
                    }
                    Err(_) => {
                        error.set(String::from("unexpected response from microphone meter"));
                        meter_failed.set(true);
                    }
                }
                meter_state.set(meter_want);
            }

            if meter_enabled {
                let raw = invoke("get_mic_level", JsValue::UNDEFINED).await;
                if let Ok(level) = serde_wasm_bindgen::from_value::<f32>(raw) {
                    mic_level.set(level.clamp(0.0, 1.0));
                }
            } else {
                mic_level.set(0.0);
            }

            let system_meter_enabled = *system.read();
            let system_meter_device = system_device.read().clone();
            let system_meter_gain = *system_gain.read() as f32 / 100.0;
            let system_meter_want = format!(
                "{}@{}@{}",
                system_meter_enabled,
                system_meter_device,
                *system_gain.read()
            );
            if system_meter_state.read().as_str() != system_meter_want {
                let args = serde_wasm_bindgen::to_value(&MeterArgs {
                    enabled: system_meter_enabled,
                    device: if system_meter_device.is_empty() {
                        None
                    } else {
                        Some(system_meter_device)
                    },
                    gain: system_meter_gain,
                })
                .unwrap();
                match serde_wasm_bindgen::from_value::<Ack>(
                    invoke("configure_system_meter", args).await,
                ) {
                    Ok(ack) if ack.ok => {
                        if *system_meter_failed.read() {
                            error.set(String::new());
                            system_meter_failed.set(false);
                        }
                    }
                    Ok(ack) => {
                        error.set(
                            ack.error
                                .unwrap_or_else(|| String::from("system audio meter failed")),
                        );
                        system_meter_failed.set(true);
                    }
                    Err(_) => {
                        error.set(String::from("unexpected response from system audio meter"));
                        system_meter_failed.set(true);
                    }
                }
                system_meter_state.set(system_meter_want);
            }

            if system_meter_enabled {
                let raw = invoke("get_system_level", JsValue::UNDEFINED).await;
                if let Ok(level) = serde_wasm_bindgen::from_value::<f32>(raw) {
                    system_level.set(level.clamp(0.0, 1.0));
                }
            } else {
                system_level.set(0.0);
            }

            let cam = camera_sel.read().clone();
            let place = corner.read().clone();
            let recording_active = status.read().recording;
            let want = if (workspace.read().starts_with("editor") && !recording_active)
                || cam.is_empty()
            {
                String::new()
            } else {
                format!("{cam}@{place}")
            };
            if bubble_state.read().as_str() != want.as_str() {
                let mut problem = String::new();
                if want.is_empty() {
                    let _ = invoke("stop_camera_preview", JsValue::UNDEFINED).await;
                    let _ = invoke("hide_bubble_window", JsValue::UNDEFINED).await;
                } else {
                    let dev = if cam == "__default__" {
                        None
                    } else {
                        Some(cam)
                    };
                    let args = serde_wasm_bindgen::to_value(&DeviceArgs { device: dev }).unwrap();
                    match serde_wasm_bindgen::from_value::<Ack>(
                        invoke("start_camera_preview", args).await,
                    ) {
                        Ok(ack) if ack.ok => {}
                        Ok(ack) => {
                            problem = ack
                                .error
                                .unwrap_or_else(|| String::from("camera preview failed"));
                        }
                        Err(_) => {
                            problem = String::from("unexpected response from engine");
                        }
                    }
                    if problem.is_empty() {
                        let args =
                            serde_wasm_bindgen::to_value(&CornerArgs { corner: place }).unwrap();
                        match serde_wasm_bindgen::from_value::<Ack>(
                            invoke("show_bubble_window", args).await,
                        ) {
                            Ok(ack) if ack.ok => {}
                            Ok(ack) => {
                                problem = ack
                                    .error
                                    .unwrap_or_else(|| String::from("camera bubble failed"))
                            }
                            Err(_) => {
                                problem = String::from("unexpected response from engine");
                            }
                        }
                    }
                }
                if problem.is_empty() {
                    // Clear only our own earlier bubble failure, never
                    // someone else's error.
                    if *bubble_failed.read() {
                        error.set(String::new());
                        bubble_failed.set(false);
                    }
                } else {
                    error.set(problem);
                    bubble_failed.set(true);
                }
                bubble_state.set(want);
            }
            sleep_ms(150).await;
        }
    });

    let recording = status.read().recording;
    let window_maximizable = workspace.read().starts_with("editor");

    rsx! {
        Stylesheets {}
        PreferencesLoader { state: preferences, error }
        WindowChrome { maximizable: window_maximizable }
        if workspace.read().starts_with("editor") {
            EditorWindow {
                on_recorder: move |_| async move {
                    let args = serde_wasm_bindgen::to_value(&WorkspaceArgs { editor: false }).unwrap();
                    let raw = invoke("set_main_workspace", args).await;
                    match serde_wasm_bindgen::from_value::<Ack>(raw) {
                        Ok(response) if response.ok => {
                            error.set(String::new());
                            workspace.set(String::from("recorder"));
                        }
                        Ok(response) => error.set(response.error.unwrap_or_else(|| {
                            String::from("Could not return to the recorder.")
                        })),
                        Err(_) => error.set(String::from("Unexpected workspace response.")),
                    }
                },
                on_projects: move |_| open_project_picker(project_picker_pending, error, workspace),
            }
        } else if workspace.read().as_str() == "settings" {
            SettingsScreen { workspace, error, busy, recording, preferences, mic_devices, system_devices: sys_devices, camera_devices: cam_devices, camera_background_busy, mic_level, system_level }
        } else {
            RecorderScreen { workspace, status, done, error, busy, capture_targets, capture_target, camera_devices: cam_devices, microphone_devices: mic_devices, saved_path, preferences, on_open_source_picker: move |kind| open_source_picker(kind), on_open_projects: move |_| open_project_picker(project_picker_pending, error, workspace) }
        }
    }
}
