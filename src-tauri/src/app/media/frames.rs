/// Returns the latest preview as binary IPC: width/height (u32 LE), sequence
/// (u64 LE), then RGBA pixels for browser `ImageData`. Native capture and
/// effects remain BGRA; conversion at this boundary prevents red/blue channel
/// swapping without complicating the hot native pipeline. An empty response
/// means no newer frame. This avoids JSON, base64 expansion, and
/// duplicate-frame transfers.
fn extend_rgba_from_bgra(output: &mut Vec<u8>, bgra: &[u8]) {
    debug_assert_eq!(bgra.len() % 4, 0);
    for pixel in bgra.as_chunks::<4>().0 {
        output.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
    }
}

fn camera_frame_changed(after: Option<u64>, current: u64) -> bool {
    // A newly opened camera starts its sequence from the beginning. A value
    // lower than `after` therefore represents a new session, not an old frame.
    after != Some(current)
}

#[tauri::command]
fn get_camera_frame(after: Option<u64>, state: State<AppState>) -> tauri::ipc::Response {
    let guard = state.1.lock().unwrap();
    let frame = guard
        .as_ref()
        .and_then(|preview| preview.slot.lock().unwrap().clone());
    drop(guard);
    match frame {
        Some(frame) if camera_frame_changed(after, frame.sequence) => {
            let mut payload = Vec::with_capacity(16 + frame.data.len());
            payload.extend_from_slice(&frame.width.to_le_bytes());
            payload.extend_from_slice(&frame.height.to_le_bytes());
            payload.extend_from_slice(&frame.sequence.to_le_bytes());
            extend_rgba_from_bgra(&mut payload, &frame.data);
            tauri::ipc::Response::new(payload)
        }
        _ => tauri::ipc::Response::new(Vec::<u8>::new()),
    }
}

#[cfg(test)]
mod camera_frame_tests {
    use super::camera_frame_changed;

    #[test]
    fn a_restarted_camera_sequence_is_delivered() {
        assert!(!camera_frame_changed(Some(42), 42));
        assert!(camera_frame_changed(Some(42), 43));
        assert!(camera_frame_changed(Some(42), 1));
    }
}

/// Returns a throttled RGBA copy of the exact composited recording output.
/// The shared frame uses `Arc` storage, so polling never copies the encoder's
/// full-resolution buffer or holds the engine lock during IPC serialization.
#[tauri::command]
fn get_recording_preview_frame(after: Option<u64>, state: State<AppState>) -> tauri::ipc::Response {
    let frame = state
        .0
        .lock()
        .unwrap_or_else(|value| value.into_inner())
        .as_ref()
        .and_then(|handle| {
            handle
                .preview
                .lock()
                .unwrap_or_else(|value| value.into_inner())
                .clone()
        });
    match frame {
        Some(frame) if !after.is_some_and(|sequence| sequence >= frame.sequence) => {
            let mut payload = Vec::with_capacity(16 + frame.data.len());
            payload.extend_from_slice(&frame.width.to_le_bytes());
            payload.extend_from_slice(&frame.height.to_le_bytes());
            payload.extend_from_slice(&frame.sequence.to_le_bytes());
            if frame.bgra {
                extend_rgba_from_bgra(&mut payload, &frame.data);
            } else {
                payload.extend_from_slice(&frame.data);
            }
            tauri::ipc::Response::new(payload)
        }
        _ => tauri::ipc::Response::new(Vec::<u8>::new()),
    }
}

#[tauri::command]
async fn get_status(app: tauri::AppHandle) -> StatusInfo {
    // Tauri dispatches async commands away from the native event-loop thread.
    // Status reads must never block the UI while an engine/device lock is busy.
    let state = app.state::<AppState>();
    // Clone both values under one preference lock. Lock guards created inside
    // a struct literal live until the literal is complete, so locking the same
    // mutex once per field would deadlock the idle startup status request.
    let (
        saved_mic_enabled,
        saved_camera_device,
        saved_camera_background,
        saved_camera_color,
        saved_camera_mirror,
        saved_camera_picture,
        saved_camera_zoom,
    ) = {
        let preferences = state.15.lock().unwrap();
        (
            preferences.microphone_enabled,
            preferences.camera_device.clone(),
            preferences.camera_background.clone(),
            preferences.camera_background_color.clone(),
            preferences.camera_mirror,
            preferences.camera_picture,
            preferences.camera_zoom_percent,
        )
    };
    let guard = state.0.lock().unwrap();
    match guard.as_ref() {
        Some(handle) => {
            use std::sync::atomic::Ordering;
            let mic_muted = handle.microphone_muted();
            let mic_level = if handle.microphone_enabled() && !mic_muted {
                let gain = state.2.lock().unwrap().gain;
                (kelios_engine::load_audio_level(&handle.mic_level) * gain).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let system_audio_muted = handle.system_audio_muted();
            let system_audio_level = if handle.system_audio_enabled() && !system_audio_muted {
                let gain = state.11.lock().unwrap().gain;
                (kelios_engine::load_audio_level(&handle.system_level) * gain).clamp(0.0, 1.0)
            } else {
                0.0
            };
            StatusInfo {
                starting: false,
                saving: false,
                recording: true,
                paused: handle.is_paused(),
                smart_zoom_enabled: handle.smart_zoom_enabled(),
                mic_enabled: handle.microphone_enabled(),
                mic_muted,
                mic_level,
                mic_device: handle.microphone_device().unwrap_or_default().to_owned(),
                system_audio_enabled: handle.system_audio_enabled(),
                system_audio_muted,
                system_audio_level,
                camera_available: handle.camera_available(),
                camera_enabled: handle.camera_enabled(),
                camera_device: state
                    .1
                    .lock()
                    .unwrap()
                    .as_ref()
                    .map(|preview| preview.device.clone())
                    .unwrap_or_default(),
                camera_background: saved_camera_background,
                camera_background_color: saved_camera_color,
                camera_mirror: saved_camera_mirror,
                camera_picture: saved_camera_picture,
                camera_zoom_percent: saved_camera_zoom,
                live_preview: handle.live_preview_enabled(),
                annotation_active: state.13.load(Ordering::Acquire),
                annotations_visible: handle.annotations_visible(),
                fps: handle.fps,
                elapsed_ms: handle.elapsed_ms(),
                frames_captured: handle.stats.frames_captured.load(Ordering::Relaxed),
                frames_encoded: handle.stats.frames_encoded.load(Ordering::Relaxed),
                frames_dropped: handle.stats.frames_dropped_capture.load(Ordering::Relaxed)
                    + handle
                        .stats
                        .frames_dropped_transform
                        .load(Ordering::Relaxed),
                zoom_active: handle.zoom.active.load(Ordering::Relaxed),
                zoom_scale: *handle.zoom.scale.lock().unwrap(),
                zoom_preset: handle.zoom.preset_id.lock().unwrap().clone(),
                error: handle.failure(),
                warning: handle.warning(),
            }
        }
        None => {
            // Storage is reserved before device/encoder startup as well as
            // while finalizing. A reservation alone does not mean "saving".
            // Keep the engine guard until this snapshot is complete so a
            // newly published recording cannot be mistaken for finalization.
            let storage = RECORDING_STORAGE.lock().unwrap();
            let (starting, saving) = idle_recording_activity(
                RECORDING_START_IN_PROGRESS.load(Ordering::Acquire),
                storage.is_some(),
            );
            drop(storage);
            StatusInfo {
                starting,
                saving,
                recording: false,
                paused: false,
                smart_zoom_enabled: false,
                mic_enabled: saved_mic_enabled,
                mic_muted: false,
                mic_level: 0.0,
                mic_device: String::new(),
                system_audio_enabled: false,
                system_audio_muted: false,
                system_audio_level: 0.0,
                camera_available: false,
                camera_enabled: false,
                camera_device: saved_camera_device,
                camera_background: saved_camera_background,
                camera_background_color: saved_camera_color,
                camera_mirror: saved_camera_mirror,
                camera_picture: saved_camera_picture,
                camera_zoom_percent: saved_camera_zoom,
                live_preview: false,
                annotation_active: false,
                annotations_visible: false,
                fps: 0,
                elapsed_ms: 0,
                frames_captured: 0,
                frames_encoded: 0,
                frames_dropped: 0,
                zoom_active: false,
                zoom_scale: 1.0,
                zoom_preset: String::from("-"),
                error: None,
                warning: None,
            }
        }
    }
}

fn idle_recording_activity(starting: bool, storage_reserved: bool) -> (bool, bool) {
    (starting, storage_reserved && !starting)
}

#[cfg(test)]
mod recording_activity_tests {
    use super::*;

    #[test]
    fn startup_never_reports_saving_before_or_after_storage_reservation() {
        assert_eq!(idle_recording_activity(true, false), (true, false));
        assert_eq!(idle_recording_activity(true, true), (true, false));
    }

    #[test]
    fn finalization_and_idle_remain_distinct() {
        assert_eq!(idle_recording_activity(false, true), (false, true));
        assert_eq!(idle_recording_activity(false, false), (false, false));
    }
}
