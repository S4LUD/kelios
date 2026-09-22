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
