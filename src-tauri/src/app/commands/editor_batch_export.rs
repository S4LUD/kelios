struct BatchRender {
    source: String,
    format: String,
    project: ProjectManifest,
    assets: Vec<(String, PathBuf)>,
    destination: PathBuf,
    quality: kelios_encode::EditorExportQuality,
}
fn execute_batch_render(
    render: BatchRender,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU64>,
) -> Result<(), String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if cancel.load(Ordering::Acquire) {
            return Err("Export canceled.".into());
        }
        let mut leases = Vec::new();
        for (_, path) in &render.assets {
            let mut options = OpenOptions::new();
            options.read(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                options.share_mode(1).custom_flags(0x00200000);
            }
            let file = options
                .open(path)
                .map_err(|_| "An export source is unavailable.".to_owned())?;
            if editor_is_link(
                &file
                    .metadata()
                    .map_err(|_| "Source metadata is unavailable.".to_owned())?,
            ) {
                return Err("Linked export sources are not supported.".to_owned());
            }
            leases.push(file);
        }
        kelios_encode::export_editor_project(
            kelios_encode::EditorExportRequest {
                project: render.project,
                assets: render.assets,
                destination: render.destination,
                quality: render.quality,
            },
            kelios_encode::EditorExportControl {
                cancel,
                progress_milli: progress,
            },
        )
        .map_err(|_| "Export failed. Source media and other queued jobs were kept.".into())
    }))
    .unwrap_or_else(|_| Err("Export worker failed; other jobs will continue.".into()))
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
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted main window required.");
    }
    let access = native_feature_access(&app).await;
    if let Err(e) = access.require(licensing::policy::Feature::CreatorTools) {
        return OpResult::err(e);
    }
    let preview_quality = match licensed_export_quality(kelios_encode::EditorExportQuality::Standard, access) {
        Ok(quality) => quality,
        Err(error) => return OpResult::err(error),
    };
    if formats.is_empty()
        || formats.len() > 3
        || formats
            .iter()
            .any(|f| !matches!(f.as_str(), "wide" | "square" | "portrait"))
    {
        return OpResult::err("Choose social formats to preview.");
    }
    tauri::async_runtime::spawn_blocking(move || {
        let result = (|| -> Result<Vec<SocialPreview>, String> {
            use base64::Engine;
            let root = default_out_dir(&app)
                .canonicalize()
                .map_err(|_| "Recordings folder is unavailable.")?;
            let selected = PathBuf::from(path);
            if editor_is_link(
                &std::fs::symlink_metadata(&selected).map_err(|_| "Project is unavailable.")?,
            ) {
                return Err("Linked projects are not supported.".into());
            }
            let selected = selected
                .canonicalize()
                .map_err(|_| "Project is unavailable.")?;
            if selected.parent() != Some(root.as_path()) {
                return Err("Choose a saved Kelios project.".into());
            }
            let (project_root, mut project) = read_editor_project(&selected)?;
            prepare_licensed_export(&mut project, access, false).map_err(str::to_owned)?;
            let mut assets = Vec::new();
            let mut dimensions = std::collections::HashMap::new();
            let mut leases = Vec::new();
            for asset in &project.assets {
                let path = editor_scoped_path(&project_root, &asset.relative_path, false)?;
                let mut options = OpenOptions::new();
                options.read(true);
                #[cfg(windows)]
                {
                    use std::os::windows::fs::OpenOptionsExt;
                    options.share_mode(1).custom_flags(0x00200000);
                }
                leases.push(
                    options
                        .open(&path)
                        .map_err(|_| "A preview source is busy or unavailable.")?,
                );
                if matches!(asset.kind, AssetKind::Video | AssetKind::Image) {
                    let probe = kelios_encode::probe_media(&path)
                        .map_err(|_| "Could not inspect a visual source.")?;
                    if let (Some(w), Some(h)) = (probe.width, probe.height) {
                        dimensions.insert(asset.id.clone(), (w, h));
                    }
                }
                assets.push((asset.id.clone(), path));
            }
            let temporary = std::env::temp_dir()
                .join(format!("kelios-social-preview-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&temporary).map_err(|_| "Could not create preview storage.")?;
            struct Cleanup(PathBuf);
            impl Drop for Cleanup {
                fn drop(&mut self) {
                    let _ = std::fs::remove_dir_all(&self.0);
                }
            }
            let _cleanup = Cleanup(temporary.clone());
            let mut previews = Vec::new();
            for format in formats {
                let aspect = match format.as_str() {
                    "wide" => kelios_project::OutputAspect::Wide,
                    "square" => kelios_project::OutputAspect::Square,
                    _ => kelios_project::OutputAspect::Portrait,
                };
                let mut sample = kelios_project::social_version(&project, aspect, &dimensions)?;
                let first = sample
                    .tracks
                    .iter()
                    .filter(|t| matches!(t.kind, TrackKind::Screen | TrackKind::Media))
                    .flat_map(|t| &t.clips)
                    .map(|c| c.timeline_start_ticks)
                    .min()
                    .ok_or("No visual clip is available.")?;
                if first > 0 {
                    sample
                        .apply_edit(EditOperation::DeleteRange {
                            start_ticks: 0,
                            end_ticks: first,
                        })
                        .map_err(|e| e.to_string())?;
                }
                let end = (u64::from(sample.timebase.ticks_per_second) * 3 / 10)
                    .min(sample.duration_ticks);
                if end < sample.duration_ticks {
                    let duration = sample.duration_ticks;
                    sample
                        .apply_edit(EditOperation::DeleteRange {
                            start_ticks: end,
                            end_ticks: duration,
                        })
                        .map_err(|e| e.to_string())?;
                }
                let video = temporary.join(format!("{format}.mp4"));
                let image = temporary.join(format!("{format}.jpg"));
                kelios_encode::export_editor_project(
                    kelios_encode::EditorExportRequest {
                        project: sample,
                        assets: assets.clone(),
                        destination: video.clone(),
                        quality: preview_quality,
                    },
                    kelios_encode::EditorExportControl {
                        cancel: Arc::new(AtomicBool::new(false)),
                        progress_milli: Arc::new(AtomicU64::new(0)),
                    },
                )
                .map_err(|_| "Could not render the social preview.")?;
                kelios_encode::generate_media_thumbnail(&video, &image)
                    .map_err(|_| "Could not prepare the preview image.")?;
                previews.push(SocialPreview {
                    format,
                    image: format!(
                        "data:image/jpeg;base64,{}",
                        base64::engine::general_purpose::STANDARD.encode(
                            std::fs::read(image).map_err(|_| "Could not read preview image.")?
                        )
                    ),
                });
            }
            Ok(previews)
        })();
        match result {
            Ok(p) => OpResult::ok(p),
            Err(e) => OpResult::err(e),
        }
    })
    .await
    .unwrap_or_else(|_| OpResult::err("Social preview failed."))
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
        let state = app.state::<AppState>();
        for (index, render) in renders.into_iter().enumerate() {
            let job_cancel = item_cancel[index].clone();
            if cancel.load(Ordering::Acquire) || job_cancel.load(Ordering::Acquire) {
                items.lock().unwrap()[index].state = "canceled".into();
                continue;
            }
            let progress = Arc::new(AtomicU64::new(0));
            let outcome = Arc::new(Mutex::new(None));
            loop {
                if cancel.load(Ordering::Acquire) || job_cancel.load(Ordering::Acquire) {
                    break;
                }
                let _coordinator = state.20.lock().unwrap();
                let mut task = state.14.lock().unwrap();
                if task
                    .as_ref()
                    .is_none_or(|t| t.outcome.lock().unwrap().is_some())
                {
                    *task = Some(EditorExportTask {
                        cancel: job_cancel.clone(),
                        progress_milli: progress.clone(),
                        outcome: outcome.clone(),
                        source_path: render.source.clone(),
                        destination: render.destination.to_string_lossy().into_owned(),
                    });
                    break;
                }
                drop(task);
                drop(_coordinator);
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            if cancel.load(Ordering::Acquire) || job_cancel.load(Ordering::Acquire) {
                items.lock().unwrap()[index].state = "canceled".into();
                *outcome.lock().unwrap() = Some(Err("Export canceled.".into()));
                continue;
            }
            items.lock().unwrap()[index].state = "running".into();
            let result = execute_batch_render(render, job_cancel.clone(), progress.clone());
            let mut list = items.lock().unwrap();
            list[index].progress = progress.load(Ordering::Acquire);
            list[index].state = if result.is_ok() {
                "complete"
            } else if cancel.load(Ordering::Acquire) || job_cancel.load(Ordering::Acquire) {
                "canceled"
            } else {
                "failed"
            }
            .into();
            list[index].error = result.as_ref().err().cloned();
            *outcome.lock().unwrap() = Some(result);
        }
        finished.store(true, Ordering::Release);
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
