#[derive(Default)]
struct AppState(
    Mutex<Option<EngineHandle>>,
    Mutex<Option<CamPreview>>,
    Mutex<MicMeterState>,
    Mutex<BubbleState>,
    AtomicU64,
    /// Serializes camera lifecycle transitions without occupying the UI
    /// thread. Media Foundation drivers are not reliably re-entrant.
    Mutex<()>,
    /// Persistent virtual-background choice, shared with any live preview.
    kelios_cam::BackgroundSettings,
    /// Countdown value and skip flag shared with the overlay window.
    AtomicU64,
    AtomicBool,
    /// Single-consumer completion handoff from any recording control window
    /// to the main UI's in-app toast.
    Mutex<Option<DoneInfo>>,
    /// Active editor handoff. Project paths remain in the native process and
    /// are never encoded into the editor window URL.
    Mutex<Option<EditorSession>>,
    /// Persistent system-audio loopback meter used while the recorder is idle.
    Mutex<SystemMeterState>,
    /// Bounded, per-project edit history for non-destructive undo and redo.
    Mutex<EditorHistory>,
    /// Whether the full-screen annotation overlay currently accepts input.
    AtomicBool,
    /// Background editor export and its shared progress/cancellation state.
    Mutex<Option<EditorExportTask>>,
    /// Validated user defaults mirrored from the atomic preferences file.
    Mutex<AppPreferences>,
    /// Desktop bounds of the active capture target for runtime preview placement.
    Mutex<Option<(i32, i32, u32, u32)>>,
    /// Selection request shared by the recorder and transient project library.
    Mutex<ProjectPickerState>,
    /// Native bounds and resize policy across Recorder and Editor workspaces.
    Mutex<WorkspaceWindowState>,
    /// Active capture-area picker request and its one-shot result.
    Mutex<AreaPickerState>,
    /// Serializes all editor snapshots, mutation publication and lifecycle
    /// changes. Never hold across await or a native file dialog.
    Mutex<()>,
    /// Native-owned immutable candidates; never accept a replacement manifest
    /// from an Apply request.
    Mutex<BTreeMap<String, Arc<EditorPreparedProposal>>>,
    Mutex<BTreeMap<String, EditorPreparationRequest>>,
    Mutex<Option<EditorAiTranscriptConsent>>,
    Mutex<ai_connection::AiRuntime>,
    Mutex<BTreeMap<String, AiEditRequest>>,
);

#[derive(Default)]
struct ProjectPickerState {
    request_id: u64,
    outcome: Option<Option<String>>,
}

#[derive(Default)]
struct WorkspaceWindowState {
    editor_active: bool,
    recorder_position: Option<tauri::PhysicalPosition<i32>>,
}

#[derive(Default)]
struct AreaPickerState {
    request_id: u64,
    display_id: String,
    display_width: u32,
    display_height: u32,
    initial_selection: Option<CaptureRegionSelection>,
    outcome: Option<Option<CaptureRegionSelection>>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct CaptureRegionSelection {
    display_id: String,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

const MAX_EDITOR_HISTORY: usize = 100;

#[derive(Clone, Default)]
struct EditorHistory {
    output_path: String,
    undo: Vec<EditorHistoryEntry>,
    redo: Vec<EditorHistoryEntry>,
}

#[derive(Clone)]
struct EditorHistoryEntry {
    project: ProjectManifest,
    label: String,
}

impl EditorHistory {
    fn reset(&mut self, output_path: &str) {
        self.output_path.clear();
        self.output_path.push_str(output_path);
        self.undo.clear();
        self.redo.clear();
    }

    fn ensure_project(&mut self, output_path: &str) {
        if self.output_path != output_path {
            self.reset(output_path);
        }
    }

    fn push_undo(&mut self, entry: EditorHistoryEntry) {
        push_bounded_history(&mut self.undo, entry);
    }

    fn push_redo(&mut self, entry: EditorHistoryEntry) {
        push_bounded_history(&mut self.redo, entry);
    }

    fn restore_steps(
        &mut self,
        mut current: ProjectManifest,
        undo: bool,
        steps: usize,
    ) -> Option<ProjectManifest> {
        for _ in 0..steps {
            let target = if undo {
                self.undo.pop()
            } else {
                self.redo.pop()
            }?;
            let reverse = EditorHistoryEntry {
                project: current,
                label: target.label,
            };
            current = target.project;
            if undo {
                self.push_redo(reverse);
            } else {
                self.push_undo(reverse);
            }
        }
        Some(current)
    }
}

fn push_bounded_history(history: &mut Vec<EditorHistoryEntry>, entry: EditorHistoryEntry) {
    if history.len() == MAX_EDITOR_HISTORY {
        history.remove(0);
    }
    history.push(entry);
}

#[derive(Serialize)]
struct EditorHistoryState {
    can_undo: bool,
    can_redo: bool,
    undo: Vec<EditorHistoryItem>,
    redo: Vec<EditorHistoryItem>,
}

#[derive(Serialize)]
struct EditorHistoryItem {
    label: String,
}

impl From<&EditorHistory> for EditorHistoryState {
    fn from(history: &EditorHistory) -> Self {
        Self {
            can_undo: !history.undo.is_empty(),
            can_redo: !history.redo.is_empty(),
            undo: history
                .undo
                .iter()
                .map(|entry| EditorHistoryItem {
                    label: entry.label.clone(),
                })
                .collect(),
            redo: history
                .redo
                .iter()
                .map(|entry| EditorHistoryItem {
                    label: entry.label.clone(),
                })
                .collect(),
        }
    }
}

#[derive(Serialize)]
struct EditorEditResult {
    project: ProjectManifest,
    can_undo: bool,
    can_redo: bool,
}

#[derive(Clone)]
struct EditorExportTask {
    cancel: Arc<AtomicBool>,
    progress_milli: Arc<AtomicU64>,
    outcome: Arc<Mutex<Option<Result<(), String>>>>,
    source_path: String,
    destination: String,
}

#[derive(Serialize)]
struct EditorExportStatus {
    state: &'static str,
    progress_milli: u64,
    destination: Option<String>,
    error: Option<String>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum CameraShape {
    #[default]
    Circle,
    Rectangle,
    Portrait,
}

impl CameraShape {
    fn next(self) -> Self {
        match self {
            Self::Circle => Self::Rectangle,
            Self::Rectangle => Self::Portrait,
            Self::Portrait => Self::Circle,
        }
    }

    fn engine(self) -> kelios_engine::CameraShape {
        match self {
            Self::Circle => kelios_engine::CameraShape::Circle,
            Self::Rectangle => kelios_engine::CameraShape::Rectangle,
            Self::Portrait => kelios_engine::CameraShape::Portrait,
        }
    }
}

struct BubbleState {
    size_index: usize,
    shape: CameraShape,
    controls_visible: bool,
}

impl Default for BubbleState {
    fn default() -> Self {
        Self {
            size_index: 1,
            shape: CameraShape::Circle,
            controls_visible: true,
        }
    }
}

struct MicMeterState {
    enabled: bool,
    device: Option<String>,
    gain: f32,
    handle: Option<kelios_engine::MicMeterHandle>,
}

impl Default for MicMeterState {
    fn default() -> Self {
        Self {
            enabled: false,
            device: None,
            gain: 1.0,
            handle: None,
        }
    }
}

impl MicMeterState {
    fn configure(
        &mut self,
        enabled: bool,
        device: Option<String>,
        gain: f32,
        can_run: bool,
    ) -> Result<(), String> {
        if self.enabled == enabled && self.device == device {
            self.gain = gain;
            if enabled && can_run && self.handle.is_none() {
                self.resume()?;
            }
            return Ok(());
        }
        self.pause();
        self.enabled = enabled;
        self.device = device;
        self.gain = gain;
        if enabled && can_run {
            self.resume()?;
        }
        Ok(())
    }

    fn pause(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.stop();
        }
    }

    fn resume(&mut self) -> Result<(), String> {
        if self.enabled && self.handle.is_none() {
            self.handle = Some(
                kelios_engine::spawn_mic_meter(self.device.clone())
                    .map_err(|err| format!("could not start microphone meter: {err:#}"))?,
            );
        }
        Ok(())
    }

    fn level(&self) -> f32 {
        (self.handle.as_ref().map_or(0.0, |handle| handle.level()) * self.gain).clamp(0.0, 1.0)
    }
}

struct SystemMeterState {
    enabled: bool,
    device: Option<String>,
    gain: f32,
    handle: Option<kelios_engine::MicMeterHandle>,
}

impl Default for SystemMeterState {
    fn default() -> Self {
        Self {
            enabled: false,
            device: None,
            gain: 1.0,
            handle: None,
        }
    }
}

impl SystemMeterState {
    fn configure(
        &mut self,
        enabled: bool,
        device: Option<String>,
        gain: f32,
        can_run: bool,
    ) -> Result<(), String> {
        if self.enabled == enabled && self.device == device {
            self.gain = gain;
            if enabled && can_run && self.handle.is_none() {
                self.resume()?;
            }
            return Ok(());
        }
        self.pause();
        self.enabled = enabled;
        self.device = device;
        self.gain = gain;
        if enabled && can_run {
            self.resume()?;
        }
        Ok(())
    }

    fn pause(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.stop();
        }
    }

    fn resume(&mut self) -> Result<(), String> {
        if self.enabled && self.handle.is_none() {
            self.handle = Some(
                kelios_engine::spawn_system_meter(self.device.clone())
                    .map_err(|err| format!("could not start system audio meter: {err:#}"))?,
            );
        }
        Ok(())
    }

    fn level(&self) -> f32 {
        (self.handle.as_ref().map_or(0.0, |handle| handle.level()) * self.gain).clamp(0.0, 1.0)
    }
}

/// A live camera preview owned by the settings UI (not the recorder).
/// The engine opens its own reader on record, so preview stops first.
struct CamPreview {
    stop: Arc<AtomicBool>,
    joins: Vec<JoinHandle<()>>,
    slot: kelios_cam::CamSlot,
    /// Canonical Windows symbolic-link ID for the physical camera.
    device: String,
}

impl CamPreview {
    fn shutdown(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for join in self.joins.drain(..) {
            let _ = join.join();
        }
    }
}

#[derive(Serialize, Clone)]
struct StartInfo {
    width: u32,
    height: u32,
    out_dir: String,
    recording_name: String,
    fps: u32,
}

#[derive(Serialize, Clone)]
struct DoneInfo {
    audio_processing_warning: Option<String>,
    output_path: String,
    format: String,
    frames_written: u64,
    backend: String,
    fps: u32,
    duration_s: f64,
    audio: bool,
    separate_media: bool,
    track_count: usize,
    project: ProjectManifest,
}

#[derive(Serialize, Clone)]
struct EditorSession {
    edit_revision: EditorRevision,
    manifest_fingerprint: Option<String>,
    output_path: String,
    project: ProjectManifest,
    asset_paths: Vec<EditorAssetPath>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_aspect_ratio: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recovery_notice: Option<String>,
}

#[derive(Serialize, Clone)]
struct EditorAssetPath {
    asset_id: String,
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    thumbnail_path: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct CombinedProjectCache {
    source_path: String,
    source_len: u64,
    source_modified_ms: u128,
    project: ProjectManifest,
}

#[derive(Serialize, Clone)]
struct EditorRecordingEntry {
    path: String,
    name: String,
    thumbnail_path: Option<String>,
    duration_s: Option<f64>,
    track_count: usize,
    size_bytes: u64,
    modified_ms: u128,
    #[serde(skip_serializing_if = "Option::is_none")]
    load_error: Option<String>,
}

#[derive(Serialize, Clone)]
struct StatusInfo {
    saving: bool,
    recording: bool,
    paused: bool,
    mic_enabled: bool,
    mic_muted: bool,
    mic_level: f32,
    mic_device: String,
    system_audio_enabled: bool,
    system_audio_muted: bool,
    system_audio_level: f32,
    camera_available: bool,
    camera_enabled: bool,
    camera_device: String,
    camera_background: String,
    camera_background_color: String,
    camera_mirror: bool,
    live_preview: bool,
    annotation_active: bool,
    annotations_visible: bool,
    fps: u32,
    elapsed_ms: u64,
    frames_captured: u64,
    frames_encoded: u64,
    frames_dropped: u64,
    zoom_active: bool,
    zoom_scale: f32,
    zoom_preset: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    warning: Option<String>,
}

#[derive(Serialize)]
struct CountdownState {
    value: u64,
    skipped: bool,
}

fn default_out_dir(app: &tauri::AppHandle) -> std::path::PathBuf {
    app.path()
        .video_dir()
        .or_else(|_| app.path().document_dir())
        .unwrap_or_else(|_| std::env::current_dir().unwrap_or_default())
        .join("Kelios Recordings")
}

fn normalized_audio_gain(gain: Option<f32>) -> f32 {
    gain.filter(|value| value.is_finite())
        .unwrap_or(1.0)
        .clamp(0.0, 2.0)
}
