//! Kelios — Tauri shell (kz-app equivalent): hosts the Dioxus UI and drives
//! the recording engine via IPC commands. The main UI never handles frames;
//! a dedicated capture-excluded monitor window receives a throttled,
//! downscaled copy of the composited output while recording.

use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex,
};
use std::thread::JoinHandle;

use kelios_engine::{start, EngineConfig, EngineHandle, OutputFormat, ToggleSource};
use kelios_project::{
    decode_manifest, summarize_float_wav, AssetKind, EditOperation, ProjectManifest, TrackKind,
    DEFAULT_WAVEFORM_POINTS_PER_SECOND,
};
use serde::{Deserialize, Serialize};
use tauri::{Manager, State};
#[cfg(not(target_os = "windows"))]
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;

/// Infallible-from-JS command result: Tauri rejects the invoke promise on
/// `Err`, which would panic the WASM caller — so errors ride in the payload.
#[derive(Serialize)]
struct OpResult<T: Serialize> {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

impl<T: Serialize> OpResult<T> {
    fn ok(data: T) -> Self {
        Self {
            ok: true,
            data: Some(data),
            error: None,
        }
    }
    fn err(error: impl Into<String>) -> Self {
        Self {
            ok: false,
            data: None,
            error: Some(error.into()),
        }
    }
}

// Platform integration and native application state.
include!("app/support/platform.rs");
include!("app/core/state.rs");

// Commands exposed to the Dioxus frontend.
include!("app/commands/settings.rs");
include!("app/commands/recording.rs");
include!("app/commands/editor_loading.rs");
include!("app/commands/project_recovery.rs");
include!("app/commands/editor_mutation.rs");
include!("app/commands/editor_export.rs");
include!("app/commands/workspace.rs");

// Native window lifecycle and positioning.
include!("app/windows/window_chrome.rs");
include!("app/windows/source_picker.rs");
include!("app/windows/project_picker.rs");
include!("app/windows/controls_menu.rs");
include!("app/windows/controls.rs");
include!("app/windows/annotation_window.rs");
include!("app/windows/bubble_layout.rs");
include!("app/windows/bubble_window.rs");

// Camera preview and binary frame IPC.
include!("app/media/camera.rs");
include!("app/media/frames.rs");

// Debug-only Dioxus page recovery.
include!("app/support/dev_reload.rs");

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .manage(AppState::default())
        .setup(|app| {
            install_dev_page_reloader(app.handle().clone());
            #[cfg(target_os = "windows")]
            if let Err(err) = register_windows_notification_identity() {
                eprintln!("could not register Kelios notification identity: {err}");
            }
            if let Some(main) = app.get_webview_window("main") {
                use_default_native_window_border(&main);
                set_window_capture_excluded(&main, true);
                sync_main_window_frame(&main);
            }
            if let Some(bubble) = app.get_webview_window("cam-bubble") {
                // Idle bubble includes UI controls; recording startup lifts
                // this only after the camera-only layout is painted.
                set_window_capture_excluded(&bubble, true);
            }
            for label in [
                "countdown-overlay",
                "recording-controls",
                "recording-preview",
                "annotation-overlay",
            ] {
                if let Some(window) = app.get_webview_window(label) {
                    configure_floating_window(&window);
                    set_window_capture_excluded(&window, true);
                }
            }
            if let Some(bubble) = app.get_webview_window("cam-bubble") {
                configure_floating_window(&bubble);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Resized(_)) {
                if let Some(main) = window.app_handle().get_webview_window("main") {
                    sync_main_window_frame(&main);
                }
            }
            // Finalize the recording on window close so the MP4 is remuxed.
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { .. } = event {
                    let state: State<AppState> = window.app_handle().state();
                    let mut guard = state.0.lock().unwrap();
                    let handle = guard.take();
                    drop(guard);
                    if let Some(handle) = handle {
                        let _ = handle.stop();
                    }
                    state.2.lock().unwrap().pause();
                    state.11.lock().unwrap().pause();
                    if let Some(export) = state.14.lock().unwrap().as_ref() {
                        export.cancel.store(true, Ordering::Release);
                    }
                    stop_preview_inner(&state);
                }
            }
            if window.label() == "source-picker" {
                if let tauri::WindowEvent::Destroyed = event {
                    let state: State<AppState> = window.app_handle().state();
                    let mut picker = state.17.lock().unwrap();
                    if picker.outcome.is_none() {
                        picker.outcome = Some(None);
                    }
                    drop(picker);
                    if let Some(main) = window.app_handle().get_webview_window("main") {
                        let _ = main.set_enabled(true);
                        let _ = main.set_focus();
                    }
                }
            }
            if window.label() == "project-picker" {
                if let tauri::WindowEvent::Destroyed = event {
                    let state: State<AppState> = window.app_handle().state();
                    let mut picker = state.18.lock().unwrap();
                    if picker.outcome.is_none() {
                        picker.outcome = Some(None);
                    }
                    drop(picker);
                    if let Some(main) = window.app_handle().get_webview_window("main") {
                        let _ = main.set_enabled(true);
                        let _ = main.set_focus();
                    }
                }
            }
            // The hidden bubble window outlives the main window and would
            // keep the process running invisibly (locking the exe on the
            // next build), so exiting the main window exits the app.
            if window.label() == "main" {
                if let tauri::WindowEvent::Destroyed = event {
                    window.app_handle().exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            start_recording,
            stop_recording,
            pause_recording,
            resume_recording,
            set_recording_microphone_muted,
            set_recording_system_audio_muted,
            set_recording_microphone_device,
            set_recording_camera_enabled,
            set_recording_live_preview,
            set_recording_zoom,
            toggle_annotation_mode,
            close_annotation_mode,
            set_annotation_scene,
            set_recording_cursor_suppressed,
            start_recording_controls_drag,
            set_recording_controls_menu,
            resize_recording_controls_menu,
            show_countdown_overlay,
            hide_countdown_overlay,
            skip_countdown,
            get_countdown_state,
            get_preferences,
            save_preferences,
            take_completed_recording,
            list_editor_recordings,
            open_editor_recording,
            delete_editor_recording,
            get_editor_session,
            rename_editor_project,
            apply_editor_edit,
            get_editor_history_state,
            undo_editor_edit,
            redo_editor_edit,
            start_editor_export,
            get_editor_export_status,
            cancel_editor_export,
            set_main_workspace,
            minimize_main_window,
            toggle_main_window_maximized,
            close_main_window,
            get_status,
            get_platform,
            list_audio_devices,
            list_capture_targets,
            open_source_picker_window,
            show_source_picker_window,
            get_source_picker_context,
            complete_source_picker,
            take_source_picker_result,
            open_project_picker_window,
            get_project_picker_request_id,
            show_project_picker_window,
            complete_project_picker,
            take_project_picker_result,
            get_capture_target_preview,
            list_cameras,
            configure_mic_meter,
            get_mic_level,
            configure_system_meter,
            get_system_level,
            start_camera_preview,
            stop_camera_preview,
            set_camera_background,
            choose_camera_background,
            get_camera_frame,
            get_recording_preview_frame,
            show_bubble_window,
            resize_camera_bubble,
            toggle_camera_shape,
            get_bubble_appearance,
            set_camera_bubble_appearance,
            hide_bubble_window,
            open_recording,
            reveal_recording
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
