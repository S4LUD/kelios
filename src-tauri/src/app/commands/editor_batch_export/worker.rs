use super::*;

pub(super) fn execute_batch_render(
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

pub(super) fn run_batch_queue(
    app: tauri::AppHandle,
    renders: Vec<BatchRender>,
    cancel: Arc<AtomicBool>,
    item_cancel: Vec<Arc<AtomicBool>>,
    items: Arc<Mutex<Vec<BatchItemStatus>>>,
    finished: Arc<AtomicBool>,
) {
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
        if let Err(ref err) = result {
            if !cancel.load(Ordering::Acquire) && !job_cancel.load(Ordering::Acquire) {
                crate::record_release_error(err);
            }
        }
        list[index].error = result.as_ref().err().cloned();
        *outcome.lock().unwrap() = Some(result);
    }
    finished.store(true, Ordering::Release);
}
