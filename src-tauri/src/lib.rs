#![recursion_limit = "256"]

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
    decode_manifest, summarize_float_wav, AssetKind, EditOperation, ProjectAsset, ProjectManifest,
    TrackKind, TranscriptSegment, TranscriptTrack, TranscriptWord,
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
    #[track_caller]
    fn err(error: impl Into<String>) -> Self {
        let error = error.into();
        record_release_error(&error);
        Self {
            ok: false,
            data: None,
            error: Some(error),
        }
    }
}

// Platform integration and native application state.
include!("app/support/release_error_log.rs");
include!("app/support/platform.rs");
include!("app/core/state.rs");
#[path = "app/core/state/audio_meters.rs"]
mod state_audio_meters;
#[path = "app/core/state/history.rs"]
mod state_history;
#[path = "app/ai/mod.rs"]
mod ai_connection;
#[path = "app/feature_policy.rs"]
mod feature_policy;
#[path = "app/feedback_identity.rs"]
mod feedback_identity;
#[path = "app/speech/mod.rs"]
mod local_speech;
#[path="app/live_transcript/mod.rs"]
mod live_transcript;

// Commands exposed to the Dioxus frontend.
include!("app/commands/settings.rs");
include!("app/commands/feature_access.rs");
include!("app/commands/feedback.rs");
include!("app/commands/editor_coordination.rs");
#[path = "app/commands/editor_transaction_store/files.rs"]
mod editor_transaction_files;
#[path = "app/commands/editor_transaction_store/recovery.rs"]
mod editor_transaction_recovery;
include!("app/commands/editor_transaction_store.rs");
include!("app/commands/editor_voice_cleanup.rs");
#[path = "app/commands/editor_proposals/compilation.rs"]
mod editor_proposal_compilation;
#[path = "app/commands/editor_proposals/application.rs"]
mod editor_proposal_application;
use editor_proposal_compilation::{compile_editor_steps, editor_changed_fields};
include!("app/commands/editor_proposals.rs");
include!("app/commands/editor_ai_tools.rs");
#[path = "app/commands/editor_ai_analysis/range.rs"]
mod editor_analysis_range;
use editor_analysis_range::{editor_analysis_guard, editor_analysis_mapping};
include!("app/commands/editor_ai_analysis.rs");
include!("app/commands/ai_connection.rs");
#[path = "app/commands/ai_editor/sandbox.rs"]
mod editor_ai_sandbox;
#[path = "app/commands/ai_editor/timeline_memory.rs"]
mod editor_ai_timeline_memory;
#[path = "app/commands/ai_editor/timeline_mentions.rs"]
mod editor_ai_timeline_mentions;
#[path = "app/commands/ai_editor/visual_context.rs"]
mod editor_ai_visual;
#[path = "app/commands/ai_editor/visual_approval.rs"]
mod editor_ai_visual_approval;
#[path = "app/commands/ai_editor/creator.rs"]
mod editor_ai_creator;
#[path = "app/commands/ai_editor/request.rs"]
mod editor_ai_request;
#[path = "app/commands/ai_editor/word_sync.rs"]
mod editor_ai_word_sync;
#[path = "app/commands/ai_editor/review.rs"]
mod editor_ai_review;
#[cfg(test)]
use editor_ai_sandbox::AiPlanEngine;
#[cfg(test)]
use editor_ai_review::ai_changes;
include!("app/commands/ai_editor.rs");
include!("app/commands/ai_chat_history.rs");
include!("app/commands/ai_edit_approval.rs");
include!("app/commands/ai_markdown.rs");
include!("app/commands/editor_transaction_tests.rs");
#[path = "app/commands/recording/finalization.rs"]
mod recording_finalization;
use recording_finalization::remove_discarded_recording;
include!("app/commands/recording.rs");
include!("app/commands/microphone_test.rs");
include!("app/support/recording_access.rs");
#[path = "app/commands/editor_loading/cache.rs"]
mod editor_loading_cache;
#[path = "app/commands/editor_loading/catalog.rs"]
mod editor_loading_catalog;
include!("app/commands/editor_loading.rs");
include!("app/commands/editor_projects.rs");
include!("app/commands/project_recovery.rs");
#[path = "app/commands/editor_mutation/history.rs"]
mod editor_mutation_history;
#[path = "app/commands/editor_mutation/labels.rs"]
mod editor_mutation_labels;
#[path = "app/commands/editor_mutation/project_files.rs"]
mod editor_mutation_project_files;
include!("app/commands/editor_mutation.rs");
#[path = "app/commands/editor_import/media.rs"]
mod editor_import_media;
#[path = "app/commands/editor_import/recording.rs"]
mod editor_import_recording;
#[path = "app/commands/editor_import/elements.rs"]
mod editor_import_elements;
include!("app/commands/editor_import.rs");
include!("app/commands/editor_transcript.rs");
include!("app/commands/editor_captions.rs");
#[cfg(test)]
#[path="app/commands/editor_caption_sync_tests.rs"]
mod editor_caption_sync_tests;
include!("app/commands/editor_creator_tools.rs");
include!("app/commands/editor_voice.rs");
#[path = "app/commands/editor_narration/application.rs"]
mod editor_narration_application;
include!("app/commands/editor_narration.rs");
#[path = "app/commands/editor_narration/voxcpm.rs"]
mod editor_narration_voxcpm;
#[path = "app/commands/editor_narration/export.rs"]
mod editor_narration_export;
#[path = "app/commands/editor_narration/packs.rs"]
mod editor_offline_packs;
include!("app/commands/editor_export.rs");
#[path = "app/commands/editor_batch_export/social.rs"]
mod editor_batch_social;
#[path = "app/commands/editor_batch_export/worker.rs"]
mod editor_batch_worker;
include!("app/commands/editor_batch_export.rs");
include!("app/commands/editor_creator_tests.rs");
include!("app/commands/workspace.rs");

// Native window lifecycle and positioning.
include!("app/windows/window_chrome.rs");
include!("app/windows/project_picker.rs");
include!("app/windows/controls_menu.rs");
#[path = "app/windows/controls/camera.rs"]
mod recording_control_camera;
include!("app/windows/controls.rs");
include!("app/windows/floating_bounds.rs");
include!("app/windows/annotation_window.rs");
include!("app/windows/area_picker.rs");
include!("app/windows/bubble_layout.rs");
include!("app/windows/bubble_window.rs");
include!("app/windows/splashscreen.rs");
include!("app/windows/system_tray.rs");
include!("app/windows/teleprompter.rs");
include!("app/windows/invisible_notes.rs");

// Camera preview and binary frame IPC.
include!("app/media/camera.rs");
include!("app/media/camera_picture.rs");
#[path = "app/media/avatar_runtime.rs"]
mod avatar_runtime;
include!("app/media/camera_avatar.rs");
include!("app/support/dev_camera_appearance.rs");
include!("app/media/frames.rs");
include!("app/media/source_previews.rs");
include!("app/media/gpu_source_previews.rs");
include!("app/media/gpu_live_previews.rs");
include!("app/media/gpu_editor_preview.rs");

// Debug-only Dioxus page recovery.
include!("app/support/dev_reload.rs");
include!("app/support/dev_recording_visibility.rs");

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    install_release_error_logger();
    let builder = tauri::Builder::default();
    // Must be registered first: duplicate launches exit before other plugins,
    // app setup, tray registration or recording/device initialization.
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        // Relaunch arguments are not editor instructions or trusted file paths.
        // Marshal restoration to the UI thread, without changing workspace,
        // dimensions, current project or recording state.
        let existing = app.clone();
        if app.run_on_main_thread(move || {
            if !application_exit_requested() {
                restore_primary_window(&existing);
            }
        }).is_err() {
            eprintln!("Could not schedule existing Kelios window restoration");
        }
    }));

    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .manage(AppState::default())
        .manage(feedback_identity::Service::default())
        .manage(FeedbackService::default())
        .manage(MicrophoneTestService::default())
        .on_page_load(|webview, _| {
            // Suppress WebView's browser menu without stopping contextmenu events;
            // components can still handle right-clicks with their own menus.
            let _ = webview.eval(
                "document.addEventListener('contextmenu', event => event.preventDefault(), true);",
            );
        })
        .setup(|app| {
            install_dev_page_reloader(app.handle().clone());
            install_system_tray(app)?;
            install_startup_fallback(app.handle().clone());
            #[cfg(target_os = "windows")]
            if let Err(err) = register_windows_notification_identity() {
                eprintln!("could not register Kelios notification identity: {err}");
            }
            if let Some(main) = app.get_webview_window("main") {
                use_default_native_window_border(&main);
                // The main window hosts the project library and editor, which
                // users need to screenshot. Only recording UI is capture-excluded.
                set_window_capture_excluded(&main, false);
                sync_main_window_frame(&main);
            }
            if let Some(splash) = app.get_webview_window("splashscreen") {
                use_default_native_window_border(&splash);
                sync_native_window_frame(&splash, false);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label()=="live-transcript"&&matches!(event,tauri::WindowEvent::Moved(_)|tauri::WindowEvent::Resized(_)) {
                live_transcript::persist_bounds(window);
            }
            if recording_toolbar_window(window.label())
                && matches!(event, tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_)
                | tauri::WindowEvent::ScaleFactorChanged { .. } | tauri::WindowEvent::Focused(_)) {
                if let Some(toolbar) = window.app_handle().get_webview_window(window.label()) {
                    keep_recording_toolbar_visible(&toolbar);
                }
            }
            if window.label() == "cam-bubble" {
                if let tauri::WindowEvent::Moved(position) = event {
                    record_camera_bubble_moved(window, *position);
                }
            }
            if window.label() == "teleprompter"
                && matches!(
                    event,
                    tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_)
                )
            {
                persist_teleprompter_bounds(window);
            }
            if window.label() == "invisible-notes"
                && matches!(event, tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_))
            {
                persist_notes_bounds(window);
            }
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Resized(_)) {
                if let Some(main) = window.app_handle().get_webview_window("main") {
                    sync_main_window_frame(&main);
                }
            }
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    if !application_exit_requested() {
                        api.prevent_close();
                        if let Some(main) = window.app_handle().get_webview_window("main") {
                            if let Err(error) = hide_main_window(&main) {
                                eprintln!("could not hide Kelios in the system tray: {error}");
                            }
                        }
                    }
                }
            }
            if window.label() == "project-picker" {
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
        })
        .invoke_handler(tauri::generate_handler![
            send_feedback,
            start_recording,
            stop_recording,
            begin_microphone_test,
            stop_microphone_test,
            cancel_microphone_test,
            get_microphone_test,
            take_microphone_test_audio,
            delete_recording,
            pause_recording,
            resume_recording,
            set_recording_smart_zoom_enabled,
            set_recording_microphone_muted,
            set_recording_microphone_enabled,
            set_recording_system_audio_muted,
            set_recording_microphone_device,
            set_recording_camera_enabled,
            set_recording_camera_device,
            set_recording_live_preview,
            set_recording_zoom,
            toggle_annotation_mode,
            get_teleprompter_state,
            save_teleprompter,
            show_teleprompter,
            hide_teleprompter,
            set_teleprompter_playing,
            restart_teleprompter,
            get_notes_state,
            live_transcript::get_live_transcript,
            live_transcript::start_live_transcript,
            live_transcript::control_live_transcript,
            live_transcript::list_live_transcripts,
            live_transcript::open_live_transcript,
            live_transcript::export_live_transcript,
            live_transcript::show_live_transcript,
            save_notes,
            show_notes,
            hide_notes,
            close_annotation_mode,
            set_annotation_input_mode,
            set_annotation_scene,
            begin_area_selection,
            get_area_selection_request,
            complete_area_selection,
            take_area_selection_result,
            dismiss_area_selection_boundary,
            set_recording_cursor_suppressed,
            start_recording_controls_drag,
            set_recording_controls_menu,
            set_recording_delete_confirmation,
            resize_recording_controls_menu,
            show_countdown_overlay,
            hide_countdown_overlay,
            skip_countdown,
            get_countdown_state,
            get_preferences,
            get_dev_recording_visibility,
            authorize_dev_project_browsing,
            set_dev_recording_visibility,
            save_preferences,
            take_completed_recording,
            list_editor_recordings,
            create_editor_project,
            open_editor_recording,
            delete_editor_recording,
            get_editor_session,
            get_editor_ai_capabilities,
            get_ai_connection,
            get_editor_ai_chat_history,
            save_editor_ai_chat_history,
            export_editor_ai_chat_history,
            import_editor_ai_chat_history,
            save_ai_connection,
            update_ai_profile_selection,
            remove_ai_key,
            begin_ai_connection_test,
            test_ai_connection,
            cancel_ai_connection_test,
            clear_ai_connection_diagnostics,
            begin_ai_editor_request,
            get_ai_edit_approval,
            set_ai_edit_approval,
            run_ai_editor_request,
            open_ai_markdown_link,
            load_ai_markdown_image,
            cancel_ai_editor_request,
            get_ai_editor_request_status,
            reply_ai_visual_approval,
            get_ai_proposal_review,
            get_ai_proposal_preview,
            undo_ai_editor_proposal,
            read_editor_ai_context,
            prepare_editor_ai_tools,
            begin_editor_local_analysis,
            run_editor_local_analysis,
            cancel_editor_local_analysis,
            set_editor_ai_transcript_consent,
            begin_editor_proposal_preparation,
            prepare_editor_proposal,
            apply_editor_proposal,
            cancel_editor_proposal,
            rename_editor_project,
            apply_editor_edit,
            import_editor_assets,
            create_editor_element,
            list_editor_fonts,
            import_editor_transcript,
            begin_editor_captions,
            get_editor_caption_status,
            cancel_editor_captions,
            apply_editor_captions,
            list_brand_presets,
            save_brand_preset,
            delete_brand_preset,
            apply_brand_preset,
            get_brand_export_quality,
            get_editor_cleanup,
            cancel_editor_cleanup,
            apply_editor_cleanup,
            begin_editor_voice,
            begin_editor_narration,
            editor_narration_voxcpm::get_editor_voxcpm_status,
            editor_narration_voxcpm::get_editor_voice_devices,
            editor_narration_voxcpm::install_editor_voxcpm_pack,
            editor_narration_voxcpm::get_editor_voxcpm_install_status,
            editor_narration_voxcpm::cancel_editor_voxcpm_install,
            editor_offline_packs::get_editor_offline_pack_status,
            editor_offline_packs::begin_editor_offline_pack_download,
            editor_offline_packs::cancel_editor_offline_pack_download,
            editor_offline_packs::get_editor_offline_pack_activity,
            editor_narration_voxcpm::choose_editor_voice_reference,
            editor_narration_voxcpm::clear_editor_voice_reference,
            get_editor_narration_status,
            get_editor_narration_activity,
            get_editor_narration_preview,
            cancel_editor_narration,
            apply_editor_narration,
            editor_narration_export::export_editor_voice_clip,
            get_editor_voice_status,
            get_editor_voice_preview,
            cancel_editor_voice,
            apply_editor_voice,
            get_editor_history_state,
            undo_editor_edit,
            redo_editor_edit,
            restore_editor_history_steps,
            start_editor_export,
            get_editor_export_status,
            cancel_editor_export,
            start_batch_export,
            preview_social_versions,
            get_batch_export_status,
            cancel_batch_export,
            cancel_batch_export_item,
            retry_batch_export,
            set_main_workspace,
            complete_startup,
            minimize_main_window,
            toggle_main_window_maximized,
            close_main_window,
            get_status,
            get_platform,
            get_app_version,
            list_audio_devices,
            list_capture_targets,
            open_project_picker_window,
            get_project_picker_request_id,
            show_project_picker_window,
            complete_project_picker,
            take_project_picker_result,
            start_capture_previews,
            stop_capture_previews,
            get_capture_preview_frame,
            get_source_preview_mode,
            sync_gpu_source_previews,
            start_native_aux_preview,
            sync_native_aux_preview,
            stop_native_aux_preview,
            start_native_editor_preview,
            sync_native_editor_preview,
            stop_native_editor_preview,
            list_cameras,
            configure_mic_meter,
            get_mic_level,
            configure_system_meter,
            get_system_level,
            start_camera_preview,
            stop_camera_preview,
            set_camera_background,
            set_camera_mirror,
            set_camera_picture,
            set_camera_zoom,
            get_camera_avatar_state,
            begin_camera_avatar_download,
            cancel_camera_avatar_download,
            set_camera_avatar,
            choose_camera_avatar_art,
            choose_camera_avatar_vrm,
            set_camera_avatar_framing,
            recenter_camera_avatar,
            set_camera_controls_menu,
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
