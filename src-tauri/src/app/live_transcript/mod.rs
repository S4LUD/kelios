use crate::*;
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
#[cfg(windows)]
mod capture;
#[cfg(windows)]
mod process;
mod store;
#[cfg(test)]
mod tests;
mod window;
pub(crate) use window::persist_bounds;
#[derive(Clone, Serialize, Deserialize, Debug)]
pub(super) struct Segment {
    pub id: u64,
    pub source: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Document {
    pub version: u32,
    pub id: String,
    pub created_ms: u64,
    pub elapsed_ms: u64,
    pub segments: Vec<Segment>,
}
#[derive(Default)]
pub(super) struct Control {
    pub stop: AtomicBool,
    pub cancel: AtomicBool,
    pub paused: AtomicBool,
    pub finished: AtomicBool,
}
#[derive(Default)]
pub(super) struct Runtime {
    document: Option<Document>,
    loaded: bool,
    phase: String,
    error: Option<String>,
    warning: Option<String>,
    partial_mic: String,
    partial_system: String,
    visible: bool,
    revision: u64,
    control: Option<Arc<Control>>,
    mic_level: f32,
    system_level: f32,
    saved: bool,
    bounds_restored: bool,
}
type Shared = Arc<Mutex<Runtime>>;
fn shared() -> Shared {
    static SERVICE: OnceLock<Shared> = OnceLock::new();
    SERVICE.get_or_init(Default::default).clone()
}
fn allowed(window: &tauri::WebviewWindow) -> bool {
    cfg!(windows)
        && matches!(window.label(), "main" | "live-transcript")
        && window
            .url()
            .is_ok_and(|url| editor_proposal_origin_allowed(&url, cfg!(debug_assertions)))
}
impl Runtime {
    fn active(&self) -> bool {
        self.control
            .as_ref()
            .is_some_and(|control| !control.finished.load(Ordering::Acquire))
    }
    fn load(&mut self, root: &Path) {
        if !self.loaded {
            self.loaded = true;
            self.document = store::newest(root);
            self.phase = "idle".into();
            self.saved = true;
        }
    }
}
#[derive(Serialize)]
pub(super) struct Snapshot {
    id: Option<String>,
    phase: String,
    created_ms: u64,
    elapsed_ms: u64,
    segments: Vec<Segment>,
    total: usize,
    partial_mic: String,
    partial_system: String,
    error: Option<String>,
    warning: Option<String>,
    visible: bool,
    revision: u64,
    mic_level: f32,
    system_level: f32,
    saved: bool,
}
fn snapshot(state: &Runtime, requested_id: Option<&str>, after: u64) -> Snapshot {
    let document = state.document.as_ref();
    let same = document.is_some_and(|d| Some(d.id.as_str()) == requested_id);
    Snapshot {
        id: document.map(|d| d.id.clone()),
        phase: state.phase.clone(),
        created_ms: document.map_or(0, |d| d.created_ms),
        elapsed_ms: document.map_or(0, |d| d.elapsed_ms),
        segments: document
            .map(|d| {
                d.segments
                    .iter()
                    .skip(if same { after as usize } else { 0 })
                    .take(200)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default(),
        total: document.map_or(0, |d| d.segments.len()),
        partial_mic: state.partial_mic.clone(),
        partial_system: state.partial_system.clone(),
        error: state.error.clone(),
        warning: state.warning.clone(),
        visible: state.visible,
        revision: state.revision,
        mic_level: state.mic_level,
        system_level: state.system_level,
        saved: state.saved,
    }
}
#[tauri::command]
pub(super) async fn get_live_transcript(
    id: Option<String>,
    after: Option<u64>,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<Snapshot> {
    if !allowed(&window) {
        return OpResult::err("Trusted transcript window required.");
    }
    tauri::async_runtime::spawn_blocking(move || {
        let root = match store::directory(&app) {
            Ok(root) => root,
            Err(e) => return OpResult::err(e),
        };
        let state = shared();
        let mut state = state.lock().unwrap();
        state.load(&root);
        OpResult::ok(snapshot(&state, id.as_deref(), after.unwrap_or(0)))
    })
    .await
    .unwrap_or_else(|_| OpResult::err("Transcript status is temporarily unavailable."))
}
#[derive(Clone, Deserialize)]
pub(super) struct Options {
    pub microphone: bool,
    pub system: bool,
    pub microphone_device: Option<String>,
    pub system_device: Option<String>,
}
#[tauri::command]
pub(super) async fn start_live_transcript(
    options: Options,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<String> {
    if !allowed(&window) {
        return OpResult::err("Trusted transcript window required.");
    }
    if !options.microphone && !options.system {
        return OpResult::err("Choose microphone, meeting audio, or both.");
    }
    #[cfg(not(windows))]
    return OpResult::err("Live transcription currently requires Windows x64.");
    #[cfg(windows)]
    tauri::async_runtime::spawn_blocking(move||{
        let root=match store::directory(&app){Ok(root)=>root,Err(e)=>return OpResult::err(e)};
        let speech=match local_speech::packs::root(&app,"captions"){Ok(root)=>root,Err(e)=>return OpResult::err(e)};
        if !local_speech::packs::installed(&speech,"captions"){return OpResult::err("Install the offline English captions pack first.");}
        if let Err(error)=capture::validate(&options){return OpResult::err(error);}
        let state=shared();let mut current=state.lock().unwrap();current.load(&root);
        if current.active(){return OpResult::err("A live transcript is already running.");}
        let id=uuid::Uuid::new_v4().to_string();let control=Arc::new(Control::default());
        let document=Document {version:1,id:id.clone(),created_ms:SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64,elapsed_ms:0,segments:Vec::new()};
        if let Err(error)=store::save(&root,&document){return OpResult::err(error);}
        current.document=Some(document);current.control=Some(control.clone());current.phase="preparing".into();
        current.error=None;current.warning=None;current.partial_mic.clear();current.partial_system.clear();current.saved=true;current.revision+=1;
        let task_state=state.clone();let task_id=id.clone();let task_control=control.clone();
        let spawned=std::thread::Builder::new().name("kelios-live-transcript".into()).spawn(move||{
            let outcome=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||process::run(&speech,&root,&options,&task_control,&task_state,&task_id)));
            let mut current=task_state.lock().unwrap();
            if current.document.as_ref().is_some_and(|d|d.id==task_id){
                match outcome {Ok(Ok(()))=>current.phase="stopped".into(),Ok(Err(error))=>{crate::record_release_error(&error);current.phase="error".into();current.error=Some(error);},Err(_)=>{let msg=String::from("Live transcription stopped unexpectedly. Your finalized text was kept.");crate::record_release_error(&msg);current.phase="error".into();current.error=Some(msg);}}
                current.mic_level=0.0;current.system_level=0.0;current.revision+=1;
            }
            task_control.stop.store(true,Ordering::Release);task_control.finished.store(true,Ordering::Release);
        });
        if spawned.is_err(){current.phase="error".into();current.error=Some("Could not start the transcript worker.".into());control.finished.store(true,Ordering::Release);return OpResult::err("Could not start live transcription.");}
        OpResult::ok(id)
    }).await.unwrap_or_else(|_|OpResult::err("Could not prepare live transcription."))
}
#[tauri::command]
pub(super) fn control_live_transcript(
    id: String,
    action: String,
    window: tauri::WebviewWindow,
) -> OpResult<()> {
    if !allowed(&window) {
        return OpResult::err("Trusted transcript window required.");
    }
    let state = shared();
    let mut state = state.lock().unwrap();
    if !state.document.as_ref().is_some_and(|doc| doc.id == id) {
        return OpResult::err("This transcript is no longer active.");
    }
    let Some(control) = state
        .control
        .clone()
        .filter(|control| !control.finished.load(Ordering::Acquire))
    else {
        return OpResult::err("The transcript is already stopped.");
    };
    match action.as_str() {
        "stop" => {
            control.stop.store(true, Ordering::Release);
            state.phase = "stopping".into();
        }
        "pause" | "resume" if matches!(state.phase.as_str(), "listening" | "paused") => {
            let paused = action == "pause";
            control.paused.store(paused, Ordering::Release);
            state.phase = if paused { "paused" } else { "listening" }.into();
        }
        _ => return OpResult::err("This transcript action is unavailable."),
    }
    state.revision += 1;
    OpResult::ok(())
}
#[tauri::command]
pub(super) async fn list_live_transcripts(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<Vec<store::Summary>> {
    if !allowed(&window) {
        return OpResult::err("Trusted transcript window required.");
    }
    tauri::async_runtime::spawn_blocking(move || match store::directory(&app) {
        Ok(root) => OpResult::ok(store::list(&root)),
        Err(e) => OpResult::err(e),
    })
    .await
    .unwrap_or_else(|_| OpResult::err("Could not list saved transcripts."))
}
#[tauri::command]
pub(super) async fn open_live_transcript(
    id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<()> {
    if !allowed(&window) {
        return OpResult::err("Trusted transcript window required.");
    }
    tauri::async_runtime::spawn_blocking(move || {
        let root = match store::directory(&app) {
            Ok(root) => root,
            Err(e) => return OpResult::err(e),
        };
        let document = match store::load(&root, &id) {
            Ok(document) => document,
            Err(e) => return OpResult::err(e),
        };
        let state = shared();
        let mut state = state.lock().unwrap();
        if state.active() {
            return OpResult::err("Stop the current transcript before opening another.");
        }
        state.document = Some(document);
        state.loaded = true;
        state.phase = "stopped".into();
        state.error = None;
        state.warning = None;
        state.partial_mic.clear();
        state.partial_system.clear();
        state.saved = true;
        state.revision += 1;
        OpResult::ok(())
    })
    .await
    .unwrap_or_else(|_| OpResult::err("Could not open this transcript."))
}
#[tauri::command]
pub(super) async fn export_live_transcript(
    id: String,
    format: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<Exported> {
    if !allowed(&window) {
        return OpResult::err("Trusted transcript window required.");
    }
    let document = {
        let state = shared();
        let state = state.lock().unwrap();
        match state.document.as_ref().filter(|d| d.id == id) {
            Some(d) => d.clone(),
            None => return OpResult::err("Open a transcript before exporting."),
        }
    };
    let text = match store::export(&document, &format) {
        Ok(text) if !text.is_empty() => text,
        Ok(_) => return OpResult::err("There is no finalized text to export yet."),
        Err(e) => return OpResult::err(e),
    };
    let base = app.path().document_dir().ok();
    tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new()
            .set_file_name(format!("Kelios transcript.{format}"))
            .add_filter("Transcript", &[format.as_str()]);
        if let Some(base) = base {
            dialog = dialog.set_directory(base);
        }
        let Some(path) = dialog.save_file() else {
            return OpResult::ok(Exported { path: None });
        };
        let parent = path.parent().unwrap_or(Path::new("."));
        let result = (|| {
            use std::io::Write;
            let mut file = tempfile::NamedTempFile::new_in(parent)
                .map_err(|_| "Could not create the export file.")?;
            file.write_all(text.as_bytes())
                .and_then(|_| file.as_file().sync_all())
                .map_err(|_| "Could not write transcript export.")?;
            file.persist(&path)
                .map_err(|_| "Could not finish transcript export.")?;
            Ok::<_, String>(())
        })();
        match result {
            Ok(()) => OpResult::ok(Exported {
                path: Some(path.to_string_lossy().into_owned()),
            }),
            Err(e) => OpResult::err(e),
        }
    })
    .await
    .unwrap_or_else(|_| OpResult::err("Transcript export stopped unexpectedly."))
}
#[derive(Serialize)]
pub(super) struct Exported {
    path: Option<String>,
}
#[tauri::command]
pub(super) fn show_live_transcript(
    visible: bool,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<()> {
    if !allowed(&window) {
        return OpResult::err("Trusted transcript window required.");
    }
    let Some(overlay) = app.get_webview_window("live-transcript") else {
        return OpResult::err(
            "The floating transcript window is unavailable. Restart Kelios after updating.",
        );
    };
    if visible {
        configure_floating_window(&overlay);
        window::restore_bounds(&overlay);
        if !require_window_capture_excluded(&overlay) {
            return OpResult::err(
                "This device could not exclude the transcript window from recording.",
            );
        }
    }
    let result = if visible {
        overlay.show()
    } else {
        overlay.hide()
    };
    if result.is_err() {
        return OpResult::err("Could not change transcript window visibility.");
    }
    let state = shared();
    let mut state = state.lock().unwrap();
    state.visible = visible;
    state.revision += 1;
    OpResult::ok(())
}
pub(crate) fn shutdown() {
    let state = shared();
    let control = state.lock().unwrap().control.clone();
    if let Some(control) = control {
        control.stop.store(true, Ordering::Release);
        let start = Instant::now();
        while !control.finished.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(4)
        {
            std::thread::sleep(Duration::from_millis(25));
        }
        control.cancel.store(true, Ordering::Release);
    }
}
