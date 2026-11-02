#![allow(non_snake_case)]

use dioxus::prelude::*;
use lucide_dioxus::{RotateCcw, SlidersHorizontal};
use kelios_project::{
    AnnotationDocument, AnnotationPoint, AnnotationScene, AnnotationStroke, AnnotationTool,
    AssetKind, AudioWaveform, EditOperation, ElementAnimation, ProjectManifest, TimelineClip,
    TrackKind, TranscriptTrack, VisualAdjustment, VisualMask,
};
use lucide_dioxus::{
    AppWindow, ArrowLeft, ArrowUpRight, AudioLines, BrushCleaning, Camera, CameraOff, Captions,
    Check, ChevronDown, ChevronUp, Circle, CircleGauge, Clapperboard, Clock3, Copy as CopyIcon,
    Ellipsis, FastForward, Highlighter, Image, Maximize2, Mic, MicOff, Minimize2, Minus, Monitor, MoveUp,
    PanelLeftClose, Pause, Pencil, Play, Plus,
    RectangleHorizontal, RectangleVertical, Redo2, RefreshCw, Rewind, Scan, Scissors, Settings,
    Sparkles, Square, StickyNote, Trash, Undo2, Volume2, VolumeX, X,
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

// Keep the composition root focused on application state and orchestration.
include!("app/modules.rs");

pub fn App() -> Element {
    use_future(complete_startup);
    if let Some(window) = auxiliary_window() {
        return window;
    }
    let mut workspace = use_signal(|| String::from("recorder"));
    let workspace_transition = use_signal(|| WorkspaceTransition::Idle);
    let initial_editor_session = use_signal(|| None::<EditorSessionInfo>);
    let project_header=use_signal(||None::<project_name_editor::ProjectNameState>);
    project_name_editor::use_project_name_bridge();
    let mut status = use_signal(StatusInfo::default);
    let mut done = use_signal(|| None::<RecordingDone>);
    let mut error = use_signal(String::new);
    // Reconcile native bounds on initial mount/hot reload as well as routes.
    // Auxiliary windows returned above never use this main-window policy.
    use_effect(move || {
        let mut editor=workspace.read().starts_with("editor");
        spawn(async move {
            loop {
            let args=serde_json::json!({"editor":editor,"reducedMotion":true});
            let raw=invoke("set_main_workspace",serde_wasm_bindgen::to_value(&args).unwrap()).await;
            let latest=workspace.peek().starts_with("editor");
            if latest!=editor {editor=latest;continue;}
            match serde_wasm_bindgen::from_value::<Ack>(raw) {
                Ok(ack) if ack.ok=>{},
                Ok(ack)=>error.set(ack.error.unwrap_or_else(||"Could not restore workspace dimensions.".into())),
                Err(_)=>error.set("Could not restore workspace dimensions.".into()),
            }
            break;
            }
        });
    });
    let busy = use_signal(|| false);
    let format = use_signal(|| String::from("mp4"));
    let fps = use_signal(|| String::from("auto"));
    let mut capture_targets = use_signal(Vec::<CaptureTargetInfo>::new);
    let mut capture_target = use_signal(String::new);
    let mut capture_region = use_signal(|| None::<CaptureRegionSelection>);
    let mut source_picker_kind = use_signal(|| String::from("display"));
    let mut mic = use_signal(|| false);
    let system = use_signal(|| false);
    let voice_processing = use_signal(|| String::from("standard"));
    let noise_suppression = use_signal(|| String::from("deepfilternet3"));
    let separate_media = use_signal(|| true);
    let live_preview = use_signal(|| false);
    let auto_zoom_enabled = use_signal(|| true);
    let auto_zoom_intensity = use_signal(|| String::from("balanced"));
    let auto_zoom_motion = use_signal(|| String::from("smooth"));
    let cursor_size_percent = use_signal(kelios_project::default_cursor_size_percent);
    let countdown_seconds = use_signal(|| 3u64);
    let mic_devices = use_signal(Vec::<AudioDevice>::new);
    let sys_devices = use_signal(Vec::<AudioDevice>::new);
    let audio_refresh = audio_device_refresh::use_audio_device_refresh(mic_devices,sys_devices);
    use_context_provider(||audio_refresh);
    // Empty string = Windows default endpoint.
    let mic_device = use_signal(String::new);
    let system_device = use_signal(String::new);
    let mic_gain = use_signal(|| 100u32);
    let system_gain = use_signal(|| 100u32);
    let mut cam_devices = use_signal(Vec::<CameraDevice>::new);
    // Empty = camera off; "__default__" = first available camera.
    let mut camera_sel = use_signal(String::new);
    let camera_background = use_signal(|| String::from("none"));
    let camera_background_name = use_signal(String::new);
    let camera_background_path = use_signal(String::new);
    let camera_background_color = use_signal(|| String::from("#4d4291"));
    let camera_mirror = use_signal(|| false);
    let camera_background_busy = use_signal(|| false);
    let corner = use_signal(|| String::from("br"));
    let camera_shape = use_signal(|| String::from("circle"));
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
        autosave_status: use_signal(String::new),
        autosave_error: use_signal(String::new),
        autosave_saved: use_signal(|| None),
        cursor_size_percent,
        format,
        fps,
        separate_media,
        live_preview,
        auto_zoom_enabled,
        auto_zoom_intensity,
        auto_zoom_motion,
        countdown_seconds,
        mic,
        mic_device,
        mic_gain,
        voice_processing,
        noise_suppression,
        system,
        system_device,
        system_gain,
        camera: camera_sel,
        camera_background,
        camera_background_name,
        camera_background_path,
        camera_background_color,
        camera_mirror,
        camera_corner: corner,
        camera_shape,
        camera_size_index,
        notifications,
        minimize: minimize_while_recording,
    };
    let dev_recording_access = use_signal(|| false);

    // Poll engine status twice a second.
    use_future(move || async move {
        loop {
            let raw = invoke("get_status", JsValue::UNDEFINED).await;
            if let Ok(info) = serde_wasm_bindgen::from_value::<StatusInfo>(raw) {
                let previous = status.read().clone();
                if previous.recording && !info.recording && !*dev_recording_access.peek() {
                    mic.set(info.mic_enabled);
                }
                if info.recording {
                    let selected_camera = if info.camera_enabled {
                        if info.camera_device.is_empty() {
                            String::from("__default__")
                        } else {
                            info.camera_device.clone()
                        }
                    } else {
                        String::new()
                    };
                    if *camera_sel.read() != selected_camera {
                        camera_sel.set(selected_camera);
                    }
                }
                if let Some(problem) = info.error.clone() {
                    error.set(format!("Recording pipeline failed: {problem}"));
                } else if let Some(warning) = info.warning.clone() {
                    error.set(warning);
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
                let region_is_missing = capture_region.read().as_ref().is_some_and(|region| {
                    !targets
                        .iter()
                        .any(|target| target.kind == "display" && target.id == region.display_id)
                });
                if region_is_missing {
                    capture_region.set(None);
                }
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

    // Camera enumeration remains independent of the live audio inventory.
    use_future(move || async move {
        let raw = invoke("list_cameras", JsValue::UNDEFINED).await;
        if let Ok(cams) = serde_wasm_bindgen::from_value::<Vec<CameraDevice>>(raw) {
            cam_devices.set(cams);
        }
    });

    let open_source_picker = move |kind: String| {
        if (status.read().recording && !dev_recording_access()) || (kind != "display" && kind != "window") {
            return;
        }
        source_picker_kind.set(kind);
        workspace.set(String::from("source-picker"));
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
    let stage_class = workspace_transition().class_name();

    rsx! {
        Stylesheets {}
        narration_creator::NarrationAwayNotice {workspace,error,transition:workspace_transition,initial_session:initial_editor_session,disabled:busy()||(recording&&!dev_recording_access())}
        PreferencesLoader { state: preferences, error }
        dev_recording_settings::DevRecordingAccessLoader { access: dev_recording_access }
        WindowChrome { maximizable: window_maximizable,project:if window_chrome::shows_project_name(&workspace.read()) {project_header()}else{None} }
        WorkspaceSwitcher { workspace, error, transition: workspace_transition, disabled: busy() || (recording && !dev_recording_access()) }
        if matches!(workspace_transition(),WorkspaceTransition::OpeningEditor|WorkspaceTransition::PreparingEditor|WorkspaceTransition::RevealingEditor) {
            workspace_switcher::EditorOpeningShell { revealing:workspace_transition()==WorkspaceTransition::RevealingEditor }
        }
        div { class: "workspace-stage {stage_class}",inert:workspace_transition().inert_attribute(),
            if workspace.read().as_str()=="editor-opening" {
                // The visible shell owns this phase; do not mount editor effects yet.
            } else if workspace.read().starts_with("editor") {
                EditorWindow {
                    initial_session: initial_editor_session,
                    project_header,
                    on_projects: move |_| workspace_switcher::transition_main_workspace(false, "projects", workspace, error, workspace_transition),
                }
            } else if workspace.read().as_str() == "projects" {
                ProjectsScreen { workspace, error, transition: workspace_transition, initial_editor_session, recording: recording && !dev_recording_access() }
            } else if workspace.read().as_str() == "settings" {
                SettingsScreen { workspace, error, busy, recording: recording && !dev_recording_access(), preferences, mic_devices, system_devices: sys_devices, camera_devices: cam_devices, camera_background_busy, mic_level, system_level }
            } else if workspace.read().as_str() == "dev-controls" {
                dev_recording_settings::DevControlsScreen { workspace, recording }
            } else if workspace.read().as_str() == "source-picker" {
                SourcePicker { workspace, targets: capture_targets, capture_target, capture_region, initial_kind: source_picker_kind, disabled: busy() || (recording && !dev_recording_access()) }
            } else if workspace.read().as_str() == "teleprompter" {
                TeleprompterScreen { workspace }
            } else if workspace.read().as_str() == "notes" {
                InvisibleNotesScreen { workspace }
            } else if workspace.read().as_str() == "live-transcript" {
                LiveTranscriptScreen { workspace }
            } else {
                RecorderScreen { workspace, transition: workspace_transition, initial_editor_session, status, done, error, busy, capture_targets, capture_target, capture_region, camera_devices: cam_devices, microphone_devices: mic_devices, saved_path, preferences, on_open_source_picker: open_source_picker, dev_recording_access: dev_recording_access() }
            }
        }
    }
}
