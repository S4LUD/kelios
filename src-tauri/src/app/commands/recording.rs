static RECORDING_START_IN_PROGRESS: AtomicBool = AtomicBool::new(false);
#[cfg(test)]
mod recording_start_tests {
    use super::*;
    #[test]
    fn concurrent_starts_are_rejected_and_failure_releases_start_reservation() {
        let flag = AtomicBool::new(false);
        let first = RecordingStartLease::acquire(&flag).unwrap();
        assert!(RecordingStartLease::acquire(&flag).is_none());
        drop(first);
        assert!(RecordingStartLease::acquire(&flag).is_some());
        let result = std::panic::catch_unwind(|| {
            let _lease = RecordingStartLease::acquire(&flag).unwrap();
            panic!("synthetic startup failure");
        });
        assert!(result.is_err());
        assert!(!flag.load(Ordering::Acquire));
    }
    #[test]
    fn publication_releases_engine_and_authorization_before_window_dispatch() {
        let engine = Arc::new(Mutex::new(None::<u8>));
        let authority = Mutex::new(None);
        let access = licensing::policy::FeatureAccess {
            advanced_camera: true,
            ..Default::default()
        };
        publish_recording_start(&engine, &authority, 42, access);
        assert_eq!(*authority.try_lock().unwrap(), Some(access));
        let (send, receive) = std::sync::mpsc::channel();
        let read = engine.clone();
        let ui = std::thread::spawn(move || {
            send.send(
                *read
                    .try_lock()
                    .expect("UI status must not wait on startup's engine guard"),
            )
            .unwrap()
        });
        assert_eq!(
            receive
                .recv_timeout(std::time::Duration::from_millis(250))
                .unwrap(),
            Some(42)
        );
        ui.join().unwrap();
    }
    #[test]
    fn native_start_and_status_do_not_occupy_the_gui_dispatch_thread() {
        let compact = |source: &str| {
            source
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
        };
        let source = compact(include_str!("recording.rs"));
        let start = source
            .rsplit("asyncfnstart_recording(")
            .next()
            .unwrap()
            .split("fnstart_recording_blocking(")
            .next()
            .unwrap();
        assert!(start.contains("spawn_blocking"));
        let worker = source
            .rsplit("fnstart_recording_blocking(")
            .next()
            .unwrap()
            .split("asyncfnstop_recording(")
            .next()
            .unwrap();
        assert!(!worker.contains("letmutguard=state.0.lock()"));
        let published = worker.find("publish_recording_start(&state.0").unwrap();
        assert!(published < worker.find("show_annotation_overlay(").unwrap());
        assert!(worker.contains("ifshow_recording_controls(&app)"));
        assert!(compact(include_str!("../media/frames.rs")).contains("asyncfnget_status("));
    }
}
struct RecordingStartLease<'a>(&'a AtomicBool);
impl<'a> RecordingStartLease<'a> {
    fn acquire(flag: &'a AtomicBool) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self(flag))
    }
}
impl Drop for RecordingStartLease<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
/// Publishing the engine and its authorization is one short critical section.
/// Return before any window dispatcher, device startup or thread join is used.
fn publish_recording_start<T>(
    slot: &Mutex<Option<T>>,
    authority: &Mutex<Option<licensing::policy::FeatureAccess>>,
    handle: T,
    access: licensing::policy::FeatureAccess,
) {
    let mut slot = slot.lock().unwrap();
    *slot = Some(handle);
    *authority.lock().unwrap() = Some(access);
}

#[tauri::command]
#[expect(
    clippy::too_many_arguments,
    reason = "Tauri command parameters define the frontend IPC contract"
)]
async fn start_recording(
    format: String,
    fps: Option<String>,
    capture_target: Option<String>,
    capture_region: Option<CaptureRegionSelection>,
    mic: Option<bool>,
    system: Option<bool>,
    mic_device: Option<String>,
    system_device: Option<String>,
    camera_device: Option<String>,
    mic_gain: Option<f32>,
    system_gain: Option<f32>,
    voice_processing: Option<String>,
    noise_suppression: Option<String>,
    corner: Option<String>,
    separate_media: Option<bool>,
    live_preview: Option<bool>,
    auto_zoom_enabled: Option<bool>,
    auto_zoom_intensity: Option<String>,
    auto_zoom_motion: Option<String>,
    app: tauri::AppHandle,
) -> OpResult<StartInfo> {
    let Some(startup) = RecordingStartLease::acquire(&RECORDING_START_IN_PROGRESS) else {
        return OpResult::err("A recording is already starting.");
    };
    let access = native_feature_access(&app).await;
    tauri::async_runtime::spawn_blocking(move || {
        let _startup = startup;
        start_recording_blocking(
            format,
            fps,
            capture_target,
            capture_region,
            mic,
            system,
            mic_device,
            system_device,
            camera_device,
            mic_gain,
            system_gain,
            voice_processing,
            noise_suppression,
            corner,
            separate_media,
            live_preview,
            auto_zoom_enabled,
            auto_zoom_intensity,
            auto_zoom_motion,
            app,
            access,
        )
    })
    .await
    .unwrap_or_else(|error| OpResult::err(format!("Recording startup failed: {error}")))
}

#[expect(
    clippy::too_many_arguments,
    reason = "Owned recording IPC options are handed to a blocking startup worker"
)]
fn start_recording_blocking(
    format: String,
    fps: Option<String>,
    capture_target: Option<String>,
    capture_region: Option<CaptureRegionSelection>,
    mic: Option<bool>,
    system: Option<bool>,
    mic_device: Option<String>,
    system_device: Option<String>,
    camera_device: Option<String>,
    mic_gain: Option<f32>,
    system_gain: Option<f32>,
    voice_processing: Option<String>,
    noise_suppression: Option<String>,
    corner: Option<String>,
    separate_media: Option<bool>,
    live_preview: Option<bool>,
    auto_zoom_enabled: Option<bool>,
    auto_zoom_intensity: Option<String>,
    auto_zoom_motion: Option<String>,
    app: tauri::AppHandle,
    access: licensing::policy::FeatureAccess,
) -> OpResult<StartInfo> {
    let state = app.state::<AppState>();
    let preferences = read_preferences(&app);
    let camera_requested = camera_device
        .as_ref()
        .is_some_and(|device| !device.is_empty());
    if preferences.cursor_size_percent != kelios_project::default_cursor_size_percent() {
        if let Err(e) = access.require(licensing::policy::Feature::AdvancedCursor) {
            return OpResult::err(e);
        }
    }
    if camera_device
        .as_ref()
        .is_some_and(|device| !device.is_empty())
        && (preferences.camera_shape != CameraShape::Circle
            || preferences.camera_background != "none")
    {
        if let Err(e) = access.require(licensing::policy::Feature::AdvancedCamera) {
            return OpResult::err(e);
        }
    }
    stop_capture_previews_now();
    state.9.lock().unwrap().take();
    if app.state::<MicrophoneTestService>().active() {
        return OpResult::err("Stop the microphone test before recording.");
    }
    if state.0.lock().unwrap().is_some() {
        return OpResult::err("already recording");
    }
    if RECORDING_STORAGE.lock().unwrap().is_some() {
        return OpResult::err("The previous recording is still saving.");
    }
    if let Some(requested_camera) = camera_device.filter(|value| !value.is_empty()) {
        let generation = state.4.fetch_add(1, Ordering::AcqRel) + 1;
        let _transition = state.5.lock().unwrap();
        let device = match canonical_camera_id(normalized_device(Some(requested_camera))) {
            Ok(device) => device,
            Err(error) => return OpResult::err(error),
        };
        let result = start_preview_inner(&state, device, generation);
        if !result.ok {
            return OpResult {
                ok: false,
                data: None,
                error: result.error,
            };
        }
    }
    // NOTE: the camera preview (if any) intentionally keeps running: the
    // floating bubble stays up during the recording and the engine never
    // opens the camera itself, so there is no exclusivity conflict.
    let format = match format.as_str() {
        "mp4" => OutputFormat::Mp4,
        "mkv" => OutputFormat::Mkv,
        other => return OpResult::err(format!("unknown format: {other}")),
    };
    let voice_processing = match voice_processing.as_deref() {
        None | Some("standard") => kelios_engine::VoiceProcessing::Standard,
        Some("studio") => kelios_engine::VoiceProcessing::Studio,
        Some("off") => kelios_engine::VoiceProcessing::Off,
        Some(other) => return OpResult::err(format!("unknown voice processing mode: {other}")),
    };
    let noise_suppression = match kelios_engine::NoiseSuppression::from_id(
        noise_suppression.as_deref().unwrap_or("deepfilternet3"),
    ) {
        Some(backend) => backend,
        None => return OpResult::err("Choose a supported noise suppression model."),
    };
    let resolved_target = if let Some(region) = capture_region {
        kelios_engine::resolve_region_target(
            &region.display_id,
            region.x,
            region.y,
            region.width,
            region.height,
        )
        .map_err(|error| format!("{error:#}"))
    } else {
        resolve_capture_target_id(capture_target.as_deref())
    };
    let capture_target = match resolved_target {
        Ok(target) => target,
        Err(err) => return OpResult::err(format!("invalid capture target: {err}")),
    };
    // "auto" paces at the selected display, or the display containing the
    // selected window, without an artificial FPS cap or encoder downgrade.
    let fps = match fps.as_deref() {
        None | Some("auto") => kelios_engine::recommended_fps_for_target(&capture_target),
        Some("24") => 24,
        Some("30") => 30,
        Some("60") => 60,
        Some(other) => return OpResult::err(format!("unknown fps: {other}")),
    };
    let target_bounds = capture_target.desktop_bounds();
    let preview_target_bounds = (
        target_bounds.x,
        target_bounds.y,
        target_bounds.width,
        target_bounds.height,
    );
    let annotation_host_bounds = match &capture_target {
        kelios_engine::CaptureTarget::Region { display_bounds, .. } => (
            display_bounds.x,
            display_bounds.y,
            display_bounds.width,
            display_bounds.height,
        ),
        _ => preview_target_bounds,
    };
    // Auto-Zoom must keep screen, camera, and annotations independently
    // compositable. A combined recording would bake overlays into the source
    // and make a later screen-only camera move impossible.
    let separate_media = separate_media.unwrap_or(true) || auto_zoom_enabled.unwrap_or(true);
    let live_preview = live_preview.unwrap_or(false);
    let auto_zoom_enabled = auto_zoom_enabled.unwrap_or(true);
    let auto_zoom_intensity = match auto_zoom_intensity.as_deref() {
        None | Some("balanced") => kelios_project::AutoZoomIntensity::Balanced,
        Some("subtle") => kelios_project::AutoZoomIntensity::Subtle,
        Some("close") => kelios_project::AutoZoomIntensity::Close,
        Some(other) => return OpResult::err(format!("unknown Auto-Zoom intensity: {other}")),
    };
    let auto_zoom_motion = match auto_zoom_motion.as_deref() {
        None | Some("smooth") => kelios_project::AutoZoomMotion::Smooth,
        Some("responsive") => kelios_project::AutoZoomMotion::Responsive,
        Some(other) => return OpResult::err(format!("unknown Auto-Zoom motion: {other}")),
    };
    // Keep the contextual camera controls available. The entire native bubble
    // remains capture-excluded while the engine records the shared camera feed.
    set_bubble_controls_visible(&app, &state, true);
    let external_camera = {
        // A camera kept warm after Off is not a request to record it. This
        // also prevents saved Pro styling from blocking camera-off Free takes.
        let slot = if camera_requested {
            state
                .1
                .lock()
                .unwrap()
                .as_ref()
                .map(|preview| preview.slot.clone())
        } else {
            None
        };
        slot.map(|slot| {
            let (size_index, shape) = {
                let bubble = state.3.lock().unwrap();
                (bubble.size_index, bubble.shape)
            };
            let (pip_width, _) = bubble_dimensions(size_index, shape);
            let bubble_window = app.get_webview_window("cam-bubble");
            let scale = bubble_window
                .as_ref()
                .and_then(|window| window.scale_factor().ok())
                .unwrap_or(1.0)
                .max(0.5);
            let placement = bubble_window
                .and_then(|window| window.outer_position().ok())
                .map(|position| kelios_engine::CameraPlacement::Absolute {
                    x: position.x - target_bounds.x,
                    y: position.y - target_bounds.y,
                })
                .unwrap_or_else(|| {
                    kelios_engine::CameraPlacement::Corner(match corner.as_deref() {
                        Some("tl") => kelios_engine::PipCorner::TopLeft,
                        Some("tr") => kelios_engine::PipCorner::TopRight,
                        Some("bl") => kelios_engine::PipCorner::BottomLeft,
                        Some("auto") => kelios_engine::PipCorner::Auto,
                        _ => kelios_engine::PipCorner::BottomRight,
                    })
                });
            kelios_engine::ExternalCameraConfig {
                slot,
                pip_width: (pip_width * scale).round().max(64.0) as u32,
                placement,
                shape: shape.engine(),
            }
        })
    };
    let recording_name = format!(
        "kelios-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );
    let has_external_camera = external_camera.is_some();
    if has_external_camera
        && (external_camera
            .as_ref()
            .is_some_and(|camera| camera.shape != kelios_engine::CameraShape::Circle)
            || !matches!(
                &state.6.read().unwrap().background,
                kelios_cam::BackgroundEffect::None
            ))
    {
        if let Err(e) = access.require(licensing::policy::Feature::AdvancedCamera) {
            return OpResult::err(e);
        }
    }
    let out_dir = default_out_dir(&app);
    let config = EngineConfig {
        fps,
        capture_target,
        out_dir: out_dir.clone(),
        recording_name: recording_name.clone(),
        format,
        separate_media,
        live_preview,
        cursor_size_percent: read_preferences(&app).cursor_size_percent.clamp(
            kelios_project::MIN_CURSOR_SIZE_PERCENT,
            kelios_project::MAX_CURSOR_SIZE_PERCENT,
        ),
        auto_zoom: kelios_project::AutoZoomSettings {
            enabled: auto_zoom_enabled,
            intensity: auto_zoom_intensity,
            motion: auto_zoom_motion,
        },
        transition_ms: 250.0,
        follow_smoothing: 0.25,
        dead_zone_px: 20.0,
        audio_mic: mic.unwrap_or(true),
        audio_system: system.unwrap_or(true),
        audio_mic_gain: normalized_audio_gain(mic_gain),
        audio_system_gain: normalized_audio_gain(system_gain),
        // Empty selection = Windows default; stale IDs fall back too.
        audio_mic_device: mic_device.filter(|s| !s.is_empty()),
        audio_system_device: system_device.filter(|s| !s.is_empty()),
        voice_processing,
        noise_suppression,
        // The camera feed is supplied as an external track/composition so its
        // capture-excluded preview controls never appear in the recording.
        camera: None,
        external_camera,
        // Generated Smart Zoom stays previewable without changing raw media.
        // Manual live zoom can be baked, so its hotkeys require authorization.
        toggles: if auto_zoom_enabled || !access.smart_zoom {
            ToggleSource::None
        } else {
            ToggleSource::Hotkeys
        },
    };
    let protected_path = if config.separate_media {
        out_dir.join(&recording_name)
    } else {
        out_dir.join(format!("{recording_name}.mp4"))
    };
    let mut protection = match reserve_recording_storage(protected_path, config.separate_media) {
        Ok(protection) => protection,
        Err(error) => return OpResult::err(error),
    };
    // The recorder publishes a level from its own microphone stream. Pause
    // the idle preview meter so the same endpoint is never opened twice.
    state.2.lock().unwrap().pause();
    state.11.lock().unwrap().pause();
    // The engine always composites or records the shared camera feed itself.
    // Excluding the whole bubble keeps its contextual controls accessible
    // without ever leaking either the preview or controls into screen capture.
    if has_external_camera {
        if let Some(bubble) = app.get_webview_window("cam-bubble") {
            require_window_capture_excluded(&bubble);
        }
    }
    match start(config) {
        Ok(handle) => {
            let effective_fps = handle.fps;
            publish_recording_start(&state.0, &RECORDING_FEATURE_AUTHORITY, handle, access);
            protection.release_on_drop = false;
            *state.16.lock().unwrap() = Some(preview_target_bounds);
            show_annotation_overlay(&app, &state, annotation_host_bounds, preview_target_bounds);
            if live_preview {
                show_recording_preview(&app, preview_target_bounds);
            } else {
                hide_recording_preview(&app);
            }
            if show_recording_controls(&app) {
                minimize_main_for_recording(&app, &state);
            } else {
                // Do not strand a running recording without accessible Stop.
                restore_main_after_recording(&app);
                eprintln!(
                    "Recording toolbar could not be shown; main recorder controls remain available"
                );
            }
            // Exact monitor size is not yet exposed by the engine handle;
            // the spike binary is the M0 acceptance vehicle for sizing.
            OpResult::ok(StartInfo {
                width: 0,
                height: 0,
                out_dir: out_dir.to_string_lossy().into_owned(),
                recording_name,
                fps: effective_fps,
            })
        }
        Err(err) => {
            hide_recording_preview(&app);
            close_area_selection(&app);
            set_bubble_controls_visible(&app, &state, true);
            let _ = state.2.lock().unwrap().resume();
            let _ = state.11.lock().unwrap().resume();
            OpResult::err(format!("failed to start recording: {err:#}"))
        }
    }
}

#[tauri::command]
async fn stop_recording(app: tauri::AppHandle) -> OpResult<DoneInfo> {
    if RECORDING_START_IN_PROGRESS.load(Ordering::Acquire) {
        return OpResult::err("Recording is still starting. Please wait for startup to finish.");
    }
    let state = app.state::<AppState>();
    *state.16.lock().unwrap() = None;
    hide_recording_preview(&app);
    hide_annotation_overlay(&app, &state);
    if let Some(overlay) = app.get_webview_window("area-selection-overlay") {
        let _ = overlay.set_ignore_cursor_events(false);
        let _ = overlay.hide();
    }
    let handle = state.0.lock().unwrap().take();
    *RECORDING_FEATURE_AUTHORITY.lock().unwrap() = None;
    let _storage = handle.as_ref().and_then(|_| finish_recording_storage());
    let result = match handle {
        Some(handle) => match tauri::async_runtime::spawn_blocking(move || handle.stop()).await {
            Ok(Ok(output)) => OpResult::ok(DoneInfo {
                audio_processing_warning: output.audio_processing_warning,
                output_path: output.output_path.to_string_lossy().into_owned(),
                format: output.format.to_string(),
                frames_written: output.frames_written,
                backend: output.backend.to_string(),
                fps: output.fps,
                duration_s: output.duration_s,
                audio: output.has_audio,
                separate_media: output.separate_media,
                track_count: output.track_count,
                project: output.project,
            }),
            Ok(Err(err)) => OpResult::err(format!("recording failed: {err:#}")),
            Err(err) => OpResult::err(format!("recording finalization failed: {err}")),
        },
        None => OpResult::err("not recording"),
    };
    set_bubble_controls_visible(&app, &state, true);
    let _ = state.2.lock().unwrap().resume();
    let _ = state.11.lock().unwrap().resume();
    if let Some(controls) = app.get_webview_window("recording-controls") {
        let _ = controls.hide();
    }
    for label in [
        "camera-controls-menu",
        "microphone-controls-menu",
        "recording-delete-confirmation",
    ] {
        if let Some(menu) = app.get_webview_window(label) {
            let _ = menu.hide();
        }
    }
    restore_main_after_recording(&app);
    if let Some(info) = result.data.as_ref() {
        let _mutation = state.20.lock().unwrap();
        if !info.separate_media {
            if let Err(error) = write_combined_project_cache(
                &app,
                std::path::Path::new(&info.output_path),
                &info.project,
            ) {
                eprintln!("could not persist combined editor project: {error}");
            }
        }
        *state.9.lock().unwrap() = Some(info.clone());
        let preserve_editor = cfg!(debug_assertions)
            && state.18.lock().unwrap().editor_active
            && state.10.lock().unwrap().is_some();
        if !preserve_editor {
            let editor_session = make_editor_session(
                &app,
                std::path::PathBuf::from(&info.output_path),
                info.project.clone(),
            );
            state.12.lock().unwrap().reset(&editor_session.output_path);
            *state.10.lock().unwrap() = Some(editor_session);
        }
        notify_recording_complete(&app, &state, info);
    }
    result
}

#[tauri::command]
fn delete_recording(app: tauri::AppHandle, state: State<AppState>) -> OpResult<()> {
    if RECORDING_START_IN_PROGRESS.load(Ordering::Acquire){return OpResult::err("Recording is still starting. Please wait for startup to finish.");}
    *state.16.lock().unwrap() = None;
    hide_recording_preview(&app);
    hide_annotation_overlay(&app, &state);
    if let Some(overlay) = app.get_webview_window("area-selection-overlay") {
        let _ = overlay.set_ignore_cursor_events(false);
        let _ = overlay.hide();
    }

    let handle = state.0.lock().unwrap().take();
    let _storage = handle.as_ref().and_then(|_| finish_recording_storage());
    let result = match handle {
        Some(handle) => match handle.stop_without_voice_processing() {
            Ok(output) => remove_discarded_recording(&app, &output.output_path),
            Err(error) => Err(format!(
                "could not finalize recording for deletion: {error:#}"
            )),
        },
        None => Err("not recording".to_string()),
    };

    set_bubble_controls_visible(&app, &state, true);
    let _ = state.2.lock().unwrap().resume();
    let _ = state.11.lock().unwrap().resume();
    if let Some(controls) = app.get_webview_window("recording-controls") {
        let _ = controls.hide();
    }
    for label in [
        "camera-controls-menu",
        "microphone-controls-menu",
        "recording-delete-confirmation",
    ] {
        if let Some(menu) = app.get_webview_window(label) {
            let _ = menu.hide();
        }
    }
    restore_main_after_recording(&app);

    match result {
        Ok(()) => OpResult::ok(()),
        Err(error) => {
            let message = format!(
                "{error}. If finalization succeeded, the file remains in Kelios Recordings."
            );
            if let Err(notification_error) =
                show_system_notification(&app, "Could not delete recording", &message)
            {
                eprintln!("could not show recording deletion error: {notification_error}");
            }
            OpResult::err(message)
        }
    }
}

fn remove_discarded_recording(
    app: &tauri::AppHandle,
    output_path: &std::path::Path,
) -> Result<(), String> {
    let recordings_root = default_out_dir(app)
        .canonicalize()
        .map_err(|error| format!("could not resolve recordings folder: {error}"))?;
    let output = output_path
        .canonicalize()
        .map_err(|error| format!("could not resolve discarded recording: {error}"))?;
    if output == recordings_root || !output.starts_with(&recordings_root) {
        return Err(format!(
            "refusing to delete recording outside {}",
            recordings_root.display()
        ));
    }
    let metadata = output
        .metadata()
        .map_err(|error| format!("could not inspect discarded recording: {error}"))?;
    if metadata.is_dir() {
        std::fs::remove_dir_all(&output)
            .map_err(|error| format!("could not delete discarded recording: {error}"))
    } else if metadata.is_file() {
        std::fs::remove_file(&output)
            .map_err(|error| format!("could not delete discarded recording: {error}"))?;
        remove_combined_audio_companions(&output, &recordings_root)
    } else {
        Err("discarded recording is not a regular file or folder".to_string())
    }
}

#[tauri::command]
fn take_completed_recording(state: State<AppState>) -> Option<DoneInfo> {
    let mut completed = state.9.lock().unwrap();
    completed.take()
}
