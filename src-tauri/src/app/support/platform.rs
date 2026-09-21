#[derive(Serialize, Clone)]
struct AudioDeviceInfo {
    id: String,
    name: String,
}

#[derive(Serialize, Clone)]
struct AudioDeviceLists {
    outputs: Vec<AudioDeviceInfo>,
    inputs: Vec<AudioDeviceInfo>,
}

#[derive(Serialize, Clone)]
struct CaptureTargetInfo {
    id: String,
    name: String,
    kind: String,
    width: u32,
    height: u32,
    primary: bool,
}

impl From<kelios_engine::CaptureSource> for CaptureTargetInfo {
    fn from(source: kelios_engine::CaptureSource) -> Self {
        Self {
            id: source.id,
            name: source.name,
            kind: match source.kind {
                kelios_engine::CaptureSourceKind::Display => String::from("display"),
                kelios_engine::CaptureSourceKind::Window => String::from("window"),
            },
            width: source.bounds.width,
            height: source.bounds.height,
            primary: source.primary,
        }
    }
}

/// Reports the native host rather than relying on WebView user-agent parsing.
#[tauri::command]
fn get_platform() -> &'static str {
    std::env::consts::OS
}

#[tauri::command]
fn list_capture_targets() -> Vec<CaptureTargetInfo> {
    kelios_engine::list_capture_sources()
        .into_iter()
        .map(Into::into)
        .collect()
}

/// Returns width/height (u32 LE) followed by RGBA pixels for a source card.
/// WGC initialization is serialized: opening many sessions simultaneously is
/// expensive on some GPU drivers and can make the picker itself stutter.
#[tauri::command]
async fn get_capture_target_preview(id: String) -> tauri::ipc::Response {
    static PREVIEW_CAPTURE_LOCK: std::sync::OnceLock<Mutex<()>> = std::sync::OnceLock::new();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let lock = PREVIEW_CAPTURE_LOCK.get_or_init(|| Mutex::new(()));
        let _guard = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        kelios_engine::capture_source_thumbnail(&id, 320, 180)
    })
    .await;
    match result {
        Ok(Ok(frame)) => {
            let mut payload = Vec::with_capacity(8 + frame.data.len());
            payload.extend_from_slice(&frame.width.to_le_bytes());
            payload.extend_from_slice(&frame.height.to_le_bytes());
            extend_rgba_from_bgra(&mut payload, &frame.data);
            tauri::ipc::Response::new(payload)
        }
        _ => tauri::ipc::Response::new(Vec::<u8>::new()),
    }
}

#[tauri::command]
fn list_audio_devices() -> AudioDeviceLists {
    let (outputs, inputs) = kelios_engine::list_devices();
    let map = |ds: Vec<kelios_engine::AudioDevice>| {
        ds.into_iter()
            .map(|d| AudioDeviceInfo {
                id: d.id,
                name: d.name,
            })
            .collect()
    };
    AudioDeviceLists {
        outputs: map(outputs),
        inputs: map(inputs),
    }
}

#[derive(Serialize, Clone)]
struct CameraDeviceInfo {
    id: String,
    name: String,
}

#[tauri::command]
fn list_cameras() -> Vec<CameraDeviceInfo> {
    kelios_engine::list_cameras()
        .into_iter()
        .map(|d| CameraDeviceInfo {
            id: d.id,
            name: d.name,
        })
        .collect()
}
