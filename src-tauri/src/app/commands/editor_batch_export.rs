#[cfg(test)]
use editor_batch_worker::execute_batch_render;

struct BatchRender {
    source: String,
    format: String,
    project: ProjectManifest,
    assets: Vec<(String, PathBuf)>,
    destination: PathBuf,
    quality: kelios_encode::EditorExportQuality,
}
#[derive(Clone, Serialize)]
struct BatchItemStatus {
    name: String,
    format: String,
    state: String,
    progress: u64,
    error: Option<String>,
    destination: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct BatchRetryItem {
    source: String,
    format: String,
}
struct BatchQueue {
    id: String,
    cancel: Arc<AtomicBool>,
    item_cancel: Vec<Arc<AtomicBool>>,
    retry: Vec<BatchRetryItem>,
    directory: PathBuf,
    quality: String,
    items: Arc<Mutex<Vec<BatchItemStatus>>>,
    finished: Arc<AtomicBool>,
}
fn batch_retry_requests(
    queue: &BatchQueue,
    index: Option<usize>,
) -> Result<Vec<BatchRetryItem>, String> {
    if !queue.finished.load(Ordering::Acquire) {
        return Err("Wait for the current queue to finish before retrying.".into());
    }
    let statuses = queue.items.lock().unwrap();
    let requests = statuses
        .iter()
        .enumerate()
        .filter(|(i, s)| {
            index.is_none_or(|wanted| wanted == *i)
                && matches!(s.state.as_str(), "failed" | "canceled")
        })
        .map(|(i, _)| queue.retry[i].clone())
        .collect::<Vec<_>>();
    if requests.is_empty() {
        return Err("There are no failed or canceled jobs to retry.".into());
    }
    Ok(requests)
}
fn batch_queue_slot() -> &'static Mutex<Option<BatchQueue>> {
    static QUEUE: std::sync::OnceLock<Mutex<Option<BatchQueue>>> = std::sync::OnceLock::new();
    QUEUE.get_or_init(|| Mutex::new(None))
}
#[derive(Serialize)]
struct BatchStatus {
    id: String,
    finished: bool,
    items: Vec<BatchItemStatus>,
}
#[derive(Serialize)]
struct SocialPreview {
    format: String,
    image: String,
}
#[tauri::command]
async fn preview_social_versions(
    path: String,
    formats: Vec<String>,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<Vec<SocialPreview>> {
    editor_batch_social::preview_social_versions(path, formats, app, window).await
}
#[tauri::command]
async fn start_batch_export(
    paths: Vec<String>,
    formats: Vec<String>,
    quality: String,
    approve_reframing: bool,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<String> {
    begin_batch_export(
        paths,
        formats,
        quality,
        approve_reframing,
        app,
        window,
        None,
    )
    .await
}
async fn begin_batch_export(
    paths: Vec<String>,
    formats: Vec<String>,
    quality: String,
    approve_reframing: bool,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    retry: Option<(PathBuf, Vec<BatchRetryItem>)>,
) -> OpResult<String> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted main window required.");
    }
    if paths.is_empty() || formats.is_empty() {
        return OpResult::err("Select projects and at least one output format.");
    }
    if formats
        .iter()
        .any(|f| !matches!(f.as_str(), "source" | "wide" | "square" | "portrait"))
    {
        return OpResult::err("Invalid output format.");
    }
    if !approve_reframing && formats.iter().any(|f| f != "source") {
        return OpResult::err("Review and approve the social framing before export.");
    }
    if batch_queue_slot()
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|q| !q.finished.load(Ordering::Acquire))
    {
        return OpResult::err("An export queue is running. Cancel it or wait for completion.");
    }
    if let Err(e) = native_feature_access(&app)
        .await
        .require(licensing::policy::Feature::CreatorTools)
    {
        return OpResult::err(e);
    }
    let directory = if let Some((directory, _)) = &retry {
        directory.clone()
    } else {
        match tauri::async_runtime::spawn_blocking(|| {
            rfd::FileDialog::new()
                .set_title("Choose an export folder")
                .pick_folder()
        })
        .await
        {
            Ok(Some(p)) => p,
            Ok(None) => return OpResult::err("Export canceled."),
            Err(_) => return OpResult::err("Could not open the folder picker."),
        }
    };
    let access = native_feature_access(&app).await;
    if let Err(e) = access.require(licensing::policy::Feature::CreatorTools) {
        return OpResult::err(e);
    }
    let export_quality = match quality.as_str() {
        "standard" => kelios_encode::EditorExportQuality::Standard,
        "high" => {
            if let Err(e) = access.require(licensing::policy::Feature::HighExport) {
                return OpResult::err(e);
            }
            kelios_encode::EditorExportQuality::High
        }
        "original" => {
            if let Err(e) = access.require(licensing::policy::Feature::SourceExport) {
                return OpResult::err(e);
            }
            kelios_encode::EditorExportQuality::Original
        }
        _ => return OpResult::err("Invalid export quality."),
    };
    let export_quality = match licensed_export_quality(export_quality, access) {
        Ok(quality) => quality,
        Err(error) => return OpResult::err(error),
    };
    let worker = app.clone();
    let saved_directory = directory.clone();
    let saved_quality = quality.clone();
    let prepared =
        tauri::async_runtime::spawn_blocking(move || -> Result<Vec<BatchRender>, String> {
            let root = default_out_dir(&worker)
                .canonicalize()
                .map_err(|_| "Recordings folder is unavailable.")?;
            let directory = directory
                .canonicalize()
                .map_err(|_| "Export folder is unavailable.")?;
            let mut renders = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for path in paths {
                let requested = PathBuf::from(path);
                if editor_is_link(
                    &std::fs::symlink_metadata(&requested)
                        .map_err(|_| "Project is unavailable.")?,
                ) {
                    return Err("Linked projects cannot be exported.".into());
                }
                let requested = requested
                    .canonicalize()
                    .map_err(|_| "Project is unavailable.")?;
                if requested.parent() != Some(root.as_path()) || !seen.insert(requested.clone()) {
                    return Err("Choose distinct saved Kelios projects.".into());
                }
                protect_active_recording_path(&requested)?;
                let (project_root, mut project) = read_editor_project(&requested)?;
                prepare_licensed_export(&mut project, access, false).map_err(str::to_owned)?;
                let mut assets = Vec::new();
                let mut dimensions = std::collections::HashMap::new();
                for asset in &project.assets {
                    let file = editor_scoped_path(&project_root, &asset.relative_path, false)?;
                    if matches!(asset.kind, AssetKind::Video | AssetKind::Image) {
                        let probe = kelios_encode::probe_media(&file)
                            .map_err(|_| "Could not inspect a visual source.")?;
                        if let (Some(w), Some(h)) = (probe.width, probe.height) {
                            dimensions.insert(asset.id.clone(), (w, h));
                        }
                    }
                    assets.push((asset.id.clone(), file));
                }
                let mut unique = std::collections::HashSet::new();
                for format in &formats {
                    if let Some((_, retry_items)) = &retry {
                        if !retry_items
                            .iter()
                            .any(|i| Path::new(&i.source) == requested && &i.format == format)
                        {
                            continue;
                        }
                    }
                    if !unique.insert(format) {
                        continue;
                    }
                    let aspect = match format.as_str() {
                        "wide" => kelios_project::OutputAspect::Wide,
                        "square" => kelios_project::OutputAspect::Square,
                        "portrait" => kelios_project::OutputAspect::Portrait,
                        _ => kelios_project::OutputAspect::Source,
                    };
                    let render = if aspect == kelios_project::OutputAspect::Source {
                        project.clone()
                    } else {
                        kelios_project::social_version(&project, aspect, &dimensions)?
                    };
                    let name = safe_import_filename(&project.project_id);
                    let destination =
                        directory.join(format!("{name}-{format}-{}.mp4", uuid::Uuid::new_v4()));
                    renders.push(BatchRender {
                        source: requested.to_string_lossy().into_owned(),
                        format: format.clone(),
                        project: render,
                        assets: assets.clone(),
                        destination,
                        quality: export_quality,
                    });
                }
            }
            Ok(renders)
        })
        .await;
    let renders = match prepared {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => return OpResult::err(e),
        Err(_) => return OpResult::err("Export preparation failed."),
    };
    let id = uuid::Uuid::new_v4().to_string();
    let cancel = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let item_cancel = renders
        .iter()
        .map(|_| Arc::new(AtomicBool::new(false)))
        .collect::<Vec<_>>();
    let retry = renders
        .iter()
        .map(|r| BatchRetryItem {
            source: r.source.clone(),
            format: r.format.clone(),
        })
        .collect::<Vec<_>>();
    let items = Arc::new(Mutex::new(
        renders
            .iter()
            .map(|r| BatchItemStatus {
                name: r.project.project_id.clone(),
                format: r.format.clone(),
                state: "queued".into(),
                progress: 0,
                error: None,
                destination: r.destination.to_string_lossy().into_owned(),
            })
            .collect::<Vec<_>>(),
    ));
    {
        let mut slot = batch_queue_slot().lock().unwrap();
        if slot
            .as_ref()
            .is_some_and(|q| !q.finished.load(Ordering::Acquire))
        {
            return OpResult::err("An export queue was started elsewhere.");
        }
        *slot = Some(BatchQueue {
            id: id.clone(),
            cancel: cancel.clone(),
            item_cancel: item_cancel.clone(),
            retry,
            directory: saved_directory,
            quality: saved_quality,
            items: items.clone(),
            finished: finished.clone(),
        });
    }
    tauri::async_runtime::spawn_blocking(move || {
        editor_batch_worker::run_batch_queue(app, renders, cancel, item_cancel, items, finished)
    });
    OpResult::ok(id)
}
#[tauri::command]
fn get_batch_export_status(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<Option<BatchStatus>> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted main window required.");
    }
    let slot = batch_queue_slot().lock().unwrap();
    let Some(queue) = slot.as_ref() else {
        return OpResult::ok(None);
    };
    let mut items = queue.items.lock().unwrap().clone();
    if let Some(task) = app.state::<AppState>().14.lock().unwrap().as_ref() {
        if let Some(item) = items
            .iter_mut()
            .find(|i| i.state == "running" && i.destination == task.destination)
        {
            item.progress = task.progress_milli.load(Ordering::Acquire);
        }
    }
    OpResult::ok(Some(BatchStatus {
        id: queue.id.clone(),
        finished: queue.finished.load(Ordering::Acquire),
        items,
    }))
}
#[tauri::command]
fn cancel_batch_export(request_id: String, window: tauri::WebviewWindow) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted main window required.");
    }
    let slot = batch_queue_slot().lock().unwrap();
    if let Some(q) = slot.as_ref().filter(|q| q.id == request_id) {
        q.cancel.store(true, Ordering::Release);
        for cancel in &q.item_cancel {
            cancel.store(true, Ordering::Release);
        }
    }
    OpResult::ok(())
}
#[tauri::command]
fn cancel_batch_export_item(
    request_id: String,
    index: usize,
    window: tauri::WebviewWindow,
) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted main window required.");
    }
    let slot = batch_queue_slot().lock().unwrap();
    let Some(q) = slot.as_ref().filter(|q| q.id == request_id) else {
        return OpResult::err("Export queue is unavailable.");
    };
    let Some(cancel) = q.item_cancel.get(index) else {
        return OpResult::err("Export job is unavailable.");
    };
    cancel.store(true, Ordering::Release);
    OpResult::ok(())
}
#[tauri::command]
async fn retry_batch_export(
    request_id: String,
    index: Option<usize>,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<String> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted main window required.");
    }
    let (requests, directory, quality) = {
        let slot = batch_queue_slot().lock().unwrap();
        let Some(q) = slot
            .as_ref()
            .filter(|q| q.id == request_id && q.finished.load(Ordering::Acquire))
        else {
            return OpResult::err("Wait for the current queue to finish before retrying.");
        };
        let requests = match batch_retry_requests(q, index) {
            Ok(r) => r,
            Err(e) => return OpResult::err(e),
        };
        (requests, q.directory.clone(), q.quality.clone())
    };
    if requests.is_empty() {
        return OpResult::err("There are no failed or canceled jobs to retry.");
    }
    let paths = requests
        .iter()
        .map(|r| r.source.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let formats = requests
        .iter()
        .map(|r| r.format.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    begin_batch_export(
        paths,
        formats,
        quality,
        true,
        app,
        window,
        Some((directory, requests)),
    )
    .await
}
