/// Starts the settings camera preview. Device discovery, first-frame waiting,
/// and any driver teardown run on a blocking worker, never Tauri's IPC/UI
/// thread. Empty/`__default__` resolves to the first physical camera's stable
/// symbolic-link ID, so selecting that same camera explicitly is a no-op.
#[tauri::command]
async fn start_camera_preview(device: Option<String>, app: tauri::AppHandle) -> OpResult<()> {
    let generation = {
        let state: State<AppState> = app.state();
        state.4.fetch_add(1, Ordering::AcqRel) + 1
    };
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let _transition = state.5.lock().unwrap();
        restore_camera_avatar(&app, &read_preferences(&app));
        if state.4.load(Ordering::Acquire) != generation {
            return OpResult::ok(());
        }
        let device = match canonical_camera_id(normalized_device(device)) {
            Ok(device) => device,
            Err(error) => return OpResult::err(error),
        };
        start_preview_inner(&state, device, generation)
    })
    .await
    {
        Ok(result) => result,
        Err(err) => OpResult::err(format!("camera switch worker failed: {err}")),
    }
}

/// Hides immediately in the UI, but retains the physical camera briefly so a
/// quick Off -> On toggle does not pay the slow Windows driver teardown/open
/// cycle. The generation makes the delayed release safely cancellable.
#[tauri::command]
fn stop_camera_preview(app: tauri::AppHandle) -> OpResult<()> {
    const CAMERA_WARM_STANDBY: std::time::Duration = std::time::Duration::from_secs(5);

    let state: State<AppState> = app.state();
    let generation = state.4.fetch_add(1, Ordering::AcqRel) + 1;
    let spawn_result = std::thread::Builder::new()
        .name(String::from("kelios-camera-standby"))
        .spawn(move || {
            std::thread::sleep(CAMERA_WARM_STANDBY);
            let state: State<AppState> = app.state();
            let _transition = state.5.lock().unwrap();
            if state.4.load(Ordering::Acquire) == generation {
                stop_preview_inner(&state);
            }
        });
    if let Err(err) = spawn_result {
        return OpResult::err(format!("could not schedule camera release: {err}"));
    }
    OpResult::ok(())
}

/// `None`/empty/`__default__` device selections all request the default camera.
fn normalized_device(device: Option<String>) -> Option<String> {
    device.filter(|s| !s.is_empty() && s != "__default__")
}

fn canonical_camera_id(requested: Option<String>) -> Result<String, String> {
    let devices = kelios_engine::list_cameras();
    select_camera_id(requested.as_deref(), &devices)
}

fn select_camera_id(
    requested: Option<&str>,
    devices: &[kelios_engine::CameraDevice],
) -> Result<String, String> {
    if devices.is_empty() {
        return Err(String::from("no camera is available"));
    }

    match requested {
        Some(requested) => devices
            .iter()
            .find(|device| device.id.eq_ignore_ascii_case(requested))
            .map(|device| device.id.clone())
            .ok_or_else(|| String::from("the selected camera is no longer available")),
        None => Ok(devices[0].id.clone()),
    }
}

fn start_preview_inner(state: &State<AppState>, device: String, generation: u64) -> OpResult<()> {
    if state
        .1
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|preview| preview.device.eq_ignore_ascii_case(&device))
    {
        return OpResult::ok(());
    }

    let raw: kelios_cam::CamSlot = Arc::new(Mutex::new(None));
    let slot: kelios_cam::CamSlot = Arc::new(Mutex::new(None));
    let stop = Arc::new(AtomicBool::new(false));
    let Some(capture_join) = kelios_cam::spawn_camera_capture(
        kelios_cam::CamRequest {
            device_id: Some(device.clone()),
            // One high-quality 16:9 feed serves every window size and shape.
            // CSS object-fit center-crops it for the circle without restarting
            // the physical camera.
            target_width: 480,
            target_height: 270,
            mirror: false,
            prefer_encoded: false,
        },
        raw.clone(),
        stop.clone(),
    ) else {
        return OpResult::err(String::from("could not start camera preview"));
    };

    let mut joins = vec![capture_join];
    match kelios_cam::spawn_background_pipeline(raw, slot.clone(), state.6.clone(), stop.clone()) {
        Ok(mut background_joins) => joins.append(&mut background_joins),
        Err(err) => {
            stop.store(true, Ordering::Release);
            for join in joins {
                let _ = join.join();
            }
            return OpResult::err(format!("could not start camera effects: {err:#}"));
        }
    }

    let candidate = CamPreview {
        stop,
        joins,
        slot,
        device,
    };

    // Keep showing the current camera until the replacement has produced a
    // real frame. This avoids blanking/flicker and detects busy or broken
    // devices instead of reporting success merely because a thread spawned.
    const FIRST_FRAME_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(6);
    let deadline = std::time::Instant::now() + FIRST_FRAME_TIMEOUT;
    loop {
        if state.4.load(Ordering::Acquire) != generation {
            retire_preview(candidate);
            return OpResult::ok(());
        }
        if candidate.slot.lock().unwrap().is_some() {
            break;
        }
        if candidate.joins.first().is_some_and(JoinHandle::is_finished) {
            retire_preview(candidate);
            return OpResult::err(String::from(
                "the selected camera could not start; it may be busy",
            ));
        }
        if std::time::Instant::now() >= deadline {
            retire_preview(candidate);
            return OpResult::err(String::from(
                "the selected camera did not deliver a frame within 6 seconds",
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }

    let previous = state.1.lock().unwrap().replace(candidate);
    if let Some(previous) = previous {
        retire_preview(previous);
    }
    OpResult::ok(())
}

/// Requests shutdown immediately, then reaps the potentially slow driver
/// thread away from both the UI and the serialized transition worker.
fn retire_preview(mut preview: CamPreview) {
    preview.stop.store(true, Ordering::Release);
    let _ = std::thread::Builder::new()
        .name(String::from("kelios-camera-retire"))
        .spawn(move || {
            for join in preview.joins.drain(..) {
                let _ = join.join();
            }
        });
}

#[tauri::command]
async fn set_camera_background(
    kind: String,
    path: Option<String>,
    color: Option<String>,
    app: tauri::AppHandle,
) -> OpResult<String> {
    if kind != "none" {
        if let Err(e) = native_feature_access(&app).await.require(feature_policy::Feature::AdvancedCamera) { return OpResult::err(e); }
    }
    match tauri::async_runtime::spawn_blocking(move || {
        let requested_path = path.filter(|value| !value.is_empty());
        let selected_path = if kind == "image" {
            requested_path.or_else(|| {
                let state: State<AppState> = app.state();
                let saved = state.15.lock().unwrap().camera_background_path.clone();
                (!saved.is_empty()).then_some(saved)
            })
        } else {
            requested_path
        };
        let effect = match kind.as_str() {
            "none" => kelios_cam::BackgroundEffect::None,
            "blur" => kelios_cam::BackgroundEffect::Blur,
            "color" => {
                let selected_color = color.clone().unwrap_or_else(|| {
                    let state: State<AppState> = app.state();
                    let value = state.15.lock().unwrap().camera_background_color.clone();
                    value
                });
                let Some(rgb) = parse_camera_color(&selected_color) else {
                    return OpResult::err("camera background color is invalid");
                };
                kelios_cam::BackgroundEffect::Color(rgb)
            }
            "image" => {
                let Some(path) = selected_path.as_deref() else {
                    return OpResult::err("camera background image is unavailable");
                };
                match kelios_cam::load_background_image(std::path::Path::new(path)) {
                    Ok(image) => kelios_cam::BackgroundEffect::Image(image),
                    Err(error) => {
                        return OpResult::err(format!("could not load background: {error:#}"));
                    }
                }
            }
            other => return OpResult::err(format!("unknown camera background: {other}")),
        };
        let state: State<AppState> = app.state();
        state.6.write().unwrap().background = effect;
        let mut preferences = state.15.lock().unwrap();
        preferences.camera_background.clone_from(&kind);
        if let Some(color) = color.filter(|value| parse_camera_color(value).is_some()) {
            preferences.camera_background_color = color;
        }
        if let Some(path) = selected_path {
            preferences.camera_background_path = path;
        }
        if let Err(error) = write_preferences(&app, &preferences) {
            return OpResult::err(error);
        }
        OpResult::ok(kind)
    })
    .await
    {
        Ok(result) => result,
        Err(error) => OpResult::err(format!("camera background worker failed: {error}")),
    }
}

/// Opens a native, filtered file picker and decodes the image away from the
/// UI thread. The previous effect stays active if the user cancels or loading
/// fails.
#[tauri::command]
async fn choose_camera_background(app: tauri::AppHandle) -> OpResult<BackgroundChoice> {
    if let Err(e) = native_feature_access(&app).await.require(feature_policy::Feature::AdvancedCamera) { return OpResult::err(e); }
    match tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Choose camera background")
            .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
            .pick_file()
        else {
            return OpResult::ok(BackgroundChoice::default());
        };
        let image = match kelios_cam::load_background_image(&path) {
            Ok(image) => image,
            Err(err) => return OpResult::err(format!("could not load background: {err:#}")),
        };
        let state: State<AppState> = app.state();
        state.6.write().unwrap().background = kelios_cam::BackgroundEffect::Image(image);
        let mut preferences = state.15.lock().unwrap();
        preferences.camera_background = String::from("image");
        preferences.camera_background_name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        preferences.camera_background_path = path.to_string_lossy().into_owned();
        if let Err(error) = write_preferences(&app, &preferences) {
            return OpResult::err(error);
        }
        OpResult::ok(BackgroundChoice {
            name: path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            path: path.to_string_lossy().into_owned(),
        })
    })
    .await
    {
        Ok(result) => result,
        Err(err) => OpResult::err(format!("background picker failed: {err}")),
    }
}

#[tauri::command]
fn set_camera_mirror(
    enabled: bool,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<()> {
    state.6.write().unwrap().mirror = enabled;
    let mut preferences = state.15.lock().unwrap();
    preferences.camera_mirror = enabled;
    match write_preferences(&app, &preferences) {
        Ok(()) => OpResult::ok(()),
        Err(error) => OpResult::err(error),
    }
}

#[derive(Default, Serialize)]
struct BackgroundChoice {
    name: String,
    path: String,
}

fn stop_preview_inner(state: &State<AppState>) {
    let preview = state.1.lock().unwrap().take();
    if let Some(prev) = preview {
        prev.shutdown();
    }
}
