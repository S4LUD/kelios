#[derive(Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum EditorBatchStep {
    CaptionMediaAlignment {settings:kelios_ai_contract::CaptionMediaAlignment},
    // Only native recognition evidence can construct this step.
    #[serde(skip_deserializing)]
    CaptionWordSync { track:String, words:Vec<kelios_project::TranscriptWord> },
    StylePreset { preset:kelios_project::BrandPreset },
    DesignedElement {settings:kelios_ai_contract::ElementDesignEdit},
    Edit {
        operation: EditOperation,
    },
    Split {
        clip: String,
        timeline_ticks: u64,
        right_alias: String,
    },
    Text {
        text: String,
        timeline_ticks: u64,
        alias: String,
        replace_clip: Option<String>,
    },
    RemoveBaseRanges {
        ranges: Vec<(u64, u64)>,
    },
    Shape {
        shape_kind: String,
        timeline_ticks: u64,
        alias: String,
    },
}

struct EditorPreparedProposal {
    ai_scope: Mutex<Option<AiProposalScope>>,
    id: String,
    approval_hash: String,
    revision: EditorRevision,
    output_path: String,
    original: ProjectManifest,
    candidate: ProjectManifest,
    fingerprint: String,
    assets: Vec<EditorStagedAsset>,
    store: EditorTransactionStore,
    cancel: Arc<AtomicBool>,
    created: std::time::Instant,
}

struct EditorPreparationRequest {
    cancel: Arc<AtomicBool>,
    started: bool,
    revision: EditorRevision,
    created: std::time::Instant,
}

fn editor_proposal_origin_allowed(url: &tauri::Url, development: bool) -> bool {
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    matches!(
        (url.scheme(), url.host_str(), url.port()),
        ("tauri", Some("localhost"), None) | ("http", Some("tauri.localhost"), None)
    ) || (development
        && url.scheme() == "http"
        && matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
        && url.port() == Some(1420))
}

fn editor_proposal_caller_allowed(window: &tauri::WebviewWindow) -> bool {
    cfg!(windows)
        && window.label() == "main"
        && window
            .url()
            .is_ok_and(|url| editor_proposal_origin_allowed(&url, cfg!(debug_assertions)))
}

fn invalidate_editor_proposals(state: &AppState) {
    invalidate_editor_analysis();
    for request in state.25.lock().unwrap().values() {request.cancel.store(true,Ordering::Release);}
    for request in state.22.lock().unwrap().values() {
        request.cancel.store(true, Ordering::Release);
    }
    for proposal in state.21.lock().unwrap().values() {
        proposal.cancel.store(true, Ordering::Release);
    }
}

#[tauri::command]
async fn begin_editor_proposal_preparation(
    expected_revision: EditorRevision,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<String> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("proposal commands require the trusted Windows editor window");
    }
    if let Err(e) = native_feature_access(&app).await.require(feature_policy::Feature::AiEditing) { return OpResult::err(e); }
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        begin_editor_proposal_preparation_blocking(expected_revision, state)
    })
    .await
    {
        Ok(result) => result,
        Err(_) => OpResult::err("could not start proposal preparation"),
    }
}

fn begin_editor_proposal_preparation_blocking(
    expected_revision: EditorRevision,
    state: State<AppState>,
) -> OpResult<String> {
    let _mutation = state.20.lock().unwrap();
    if !state.18.lock().unwrap().editor_active {
        return OpResult::err("open the editor before preparing changes");
    }
    let Some(current) = state.10.lock().unwrap().clone() else {
        return OpResult::err("no editor project is open");
    };
    if let Err(error) = expected_revision.require_current(&current.edit_revision) {
        return OpResult::err(error);
    }
    let mut requests = state.22.lock().unwrap();
    requests.retain(|_, request| {
        let keep =
            request.created.elapsed().as_secs() < 900 && request.revision == current.edit_revision;
        if !keep {
            request.cancel.store(true, Ordering::Release);
        }
        keep
    });
    if requests.len() >= 16 {
        return OpResult::err("too many active preparation requests");
    }
    let id = uuid::Uuid::new_v4().to_string();
    requests.insert(
        id.clone(),
        EditorPreparationRequest {
            cancel: Arc::new(AtomicBool::new(false)),
            started: false,
            revision: current.edit_revision,
            created: std::time::Instant::now(),
        },
    );
    OpResult::ok(id)
}

#[derive(Serialize)]
struct EditorProposalPreview {
    proposal_id: String,
    approval_token: String,
    candidate_hash: String,
    revision: EditorRevision,
    changed_fields: Vec<String>,
    candidate: ProjectManifest,
}

#[derive(Serialize)]
struct EditorProposalApplied {
    receipt: EditorApplyReceipt,
    session: EditorSession,
    can_undo: bool,
    can_redo: bool,
    durable_receipt: bool,
}

fn editor_manifest_fingerprint(
    app: &tauri::AppHandle,
    output: &Path,
) -> Result<Option<String>, String> {
    let manifest = if output.is_dir() {
        output.join("project.json")
    } else {
        combined_cache_path(app, output)?
    };
    match manifest.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
        Ok(_) => Ok(Some(editor_digest(&editor_read_bounded(
            &manifest,
            MAX_TRANSACTION_PAYLOAD as u64,
        )?))),
    }
}

fn editor_transaction_store(
    app: &tauri::AppHandle,
    output_path: &Path,
) -> Result<EditorTransactionStore, String> {
    let canonical = output_path.canonicalize().map_err(|e| e.to_string())?;
    let combined = !canonical.is_dir();
    let manifest = if combined {
        combined_cache_path(app, &canonical)?
    } else {
        canonical.join("project.json")
    };
    let parent = manifest.parent().ok_or("manifest parent unavailable")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let records = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("editor-transactions")
        .join(editor_digest(canonical.to_string_lossy().as_bytes()));
    let mut store = EditorTransactionStore::new(
        manifest,
        editor_asset_root(&canonical).to_owned(),
        records,
        combined,
    )?;
    store.source = if combined { Some(canonical) } else { None };
    Ok(store)
}

fn editor_generated_assets_folder(store: &EditorTransactionStore, output: &Path) -> Result<String, String> {
    // Windows canonical paths can carry a verbatim prefix (\\?\). Derive
    // both sides from canonical locations before comparing path components.
    let output = output.canonicalize().map_err(|_| "project location unavailable")?;
    let folder = editor_import_directory(&output);
    let relative = folder.strip_prefix(&store.assets)
        .map_err(|_| "generated assets must stay inside the project")?
        .to_string_lossy().replace('\\', "/");
    editor_safe_relative(&relative)?;
    Ok(relative)
}

fn recover_editor_transactions(app: &tauri::AppHandle, output_path: &Path) -> Result<(), String> {
    editor_transaction_store(app, output_path)?.recover()
}

fn editor_transaction_payload(
    store: &EditorTransactionStore,
    output: &Path,
    project: &ProjectManifest,
) -> Result<Vec<u8>, String> {
    if store.combined {
        let source = output.canonicalize().map_err(|e| e.to_string())?;
        let (source_len, source_modified_ms) = source_fingerprint(&source)?;
        kelios_project::serialize_bounded_json(&CombinedProjectCache {
            source_path: source.to_string_lossy().into_owned(),
            source_len,
            source_modified_ms,
            project: project.clone(),
        }, kelios_project::MAX_PROJECT_CACHE_BYTES)
        .map_err(|e| e.to_string())
    } else {
        kelios_project::encode_manifest(project).map_err(|e| e.to_string())
    }
}


#[tauri::command]
async fn prepare_editor_proposal(
    request_id: String,
    steps: Vec<EditorBatchStep>,
    expected_revision: EditorRevision,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<EditorProposalPreview> {
    let state: State<AppState> = app.state();
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("proposal commands require the trusted Windows editor window");
    }
    let current = {
        let _mutation = state.20.lock().unwrap();
        if !state.18.lock().unwrap().editor_active {
            return OpResult::err("editor is no longer active");
        }
        if recording_blocks_editor_actions(&state) {
            return OpResult::err("stop recording before preparing editor changes");
        }
        let Some(current) = state.10.lock().unwrap().clone() else {
            return OpResult::err("no editor project is open");
        };
        if let Err(error) = expected_revision.require_current(&current.edit_revision) {
            return OpResult::err(error);
        }
        current
    };
    let cancel = {
        let mut requests = state.22.lock().unwrap();
        if requests
            .values()
            .any(|request| request.started && !request.cancel.load(Ordering::Acquire))
        {
            return OpResult::err("another proposal preparation is already active");
        }
        let Some(request) = requests.get_mut(&request_id) else {
            return OpResult::err("preparation request unavailable");
        };
        if request.started
            || request.created.elapsed().as_secs() >= 900
            || request.revision != expected_revision
            || request.cancel.load(Ordering::Acquire)
        {
            return OpResult::err("preparation request invalid, canceled or expired");
        }
        request.started = true;
        request.cancel.clone()
    };
    let worker = app.clone();
    let cleanup_id = request_id.clone();
    let timeout_cancel = cancel.clone();
    let worker_task = tauri::async_runtime::spawn_blocking(move || {
        let id = request_id;
        let approval_token = uuid::Uuid::new_v4().to_string();
        let output = PathBuf::from(&current.output_path)
            .canonicalize()
            .map_err(|e| e.to_string())?;
        let store = editor_transaction_store(&worker, &output)?;
        let fingerprint = store.fingerprint(&current.project, &cancel, false)?.0;
        let folder = editor_generated_assets_folder(&store, &output)?;
        let (candidate, assets) = compile_editor_steps(
            &current.project,
            &steps,
            &id,
            &folder,
            |text| {
                let render = store
                    .records
                    .join(format!("render-{}.png", uuid::Uuid::new_v4()));
                let result = kelios_encode::render_svg_asset(text.as_bytes(), &render)
                    .map_err(|e| e.to_string())
                    .and_then(|_| editor_read_bounded(&render, MAX_TRANSACTION_PAYLOAD as u64));
                let _ = std::fs::remove_file(render);
                result
            },
            &cancel,
        )?;
        let source = current
            .project
            .recording_source_asset_id
            .as_ref()
            .and_then(|id| current.project.assets.iter().find(|a| &a.id == id))
            .or_else(|| {
                current
                    .project
                    .assets
                    .iter()
                    .find(|a| a.kind == AssetKind::Video)
            });
        if let Some(source) = source {
            let probe = kelios_encode::probe_media(&editor_scoped_path(
                &store.assets,
                &source.relative_path,
                false,
            )?)
            .map_err(|_| "could not preflight source dimensions")?;
            if let (Some(width), Some(height)) = (probe.width, probe.height) {
                let (width, height) = candidate.output_canvas.dimensions(width, height);
                if width > 8192
                    || height > 8192
                    || u64::from(width) * u64::from(height) > 33_554_432
                {
                    return Err(
                        "candidate canvas exceeds safe proposal limits; video was not downscaled"
                            .into(),
                    );
                }
            }
        }
        let changed_fields = editor_changed_fields(&current.project, &candidate)?;
        if changed_fields.is_empty() {
            return Err("proposal contains no changes".into());
        }
        let candidate_hash = editor_candidate_digest(
            &candidate,
            &fingerprint,
            assets
                .iter()
                .map(|a| (a.relative_path.as_str(), editor_digest(&a.bytes))),
        )?;
        let revision = current.edit_revision.clone();
        let prepared = EditorPreparedProposal {
            ai_scope:Mutex::new(None),
            id: id.clone(),
            approval_hash: editor_digest(approval_token.as_bytes()),
            revision: revision.clone(),
            output_path: current.output_path,
            original: current.project,
            candidate: candidate.clone(),
            fingerprint,
            assets,
            store,
            cancel,
            created: std::time::Instant::now(),
        };
        let state: State<AppState> = worker.state();
        let _mutation = state.20.lock().unwrap();
        if !state.18.lock().unwrap().editor_active {
            return Err("editor closed during preparation".into());
        }
        let active = state
            .10
            .lock()
            .unwrap()
            .clone()
            .ok_or("editor project closed during preparation")?;
        revision.require_current(&active.edit_revision)?;
        if prepared.cancel.load(Ordering::Acquire) {
            return Err("edit preparation canceled".into());
        }
        let mut proposals = state.21.lock().unwrap();
        proposals.retain(|_, p| {
            let keep = p.revision == revision && p.created.elapsed().as_secs() < 900;
            if !keep {
                p.cancel.store(true, Ordering::Release);
            }
            keep
        });
        if proposals.len() >= 16 {
            return Err("too many pending proposals; cancel one first".into());
        }
        let retained: usize = proposals
            .values()
            .map(|p| {
                p.assets.iter().map(|a| a.bytes.len()).sum::<usize>()
                    + serde_json::to_vec(&p.original).map_or(MAX_TRANSACTION_PAYLOAD, |b| b.len())
                    + serde_json::to_vec(&p.candidate).map_or(MAX_TRANSACTION_PAYLOAD, |b| b.len())
            })
            .sum();
        if retained
            + prepared.assets.iter().map(|a| a.bytes.len()).sum::<usize>()
            + serde_json::to_vec(&prepared.original)
                .map_err(|e| e.to_string())?
                .len()
            + serde_json::to_vec(&prepared.candidate)
                .map_err(|e| e.to_string())?
                .len()
            > 128 * 1024 * 1024
        {
            return Err("pending proposals exceed memory limits; cancel one first".into());
        }
        proposals.insert(id.clone(), Arc::new(prepared));
        Ok::<_, String>(EditorProposalPreview {
            proposal_id: id,
            approval_token,
            candidate_hash,
            revision,
            changed_fields,
            candidate,
        })
    });
    let result = match tokio::time::timeout(std::time::Duration::from_secs(30), worker_task).await {
        Ok(result) => result,
        Err(_) => {
            timeout_cancel.store(true, Ordering::Release);
            state.22.lock().unwrap().remove(&cleanup_id);
            return OpResult::err("proposal preparation timed out; no edits were applied");
        }
    };
    state.22.lock().unwrap().remove(&cleanup_id);
    match result {
        Ok(Ok(value)) => OpResult::ok(value),
        Ok(Err(error)) => OpResult::err(error),
        Err(_) => OpResult::err("proposal preparation failed"),
    }
}

#[tauri::command]
async fn apply_editor_proposal(
    automatic: Option<bool>,
    proposal_id: String,
    approval_token: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<EditorProposalApplied> {
    editor_proposal_application::apply_editor_proposal(
        automatic, proposal_id, approval_token, app, window,
    ).await
}

#[tauri::command]
async fn cancel_editor_proposal(
    proposal_id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("proposal commands require the trusted Windows editor window");
    }
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        if let Some(request) = state.22.lock().unwrap().remove(&proposal_id) {
            request.cancel.store(true, Ordering::Release);
        }
        if let Some(proposal) = state.21.lock().unwrap().remove(&proposal_id) {
            proposal.cancel.store(true, Ordering::Release);
        }
        OpResult::ok(())
    })
    .await
    {
        Ok(result) => result,
        Err(_) => OpResult::err("could not cancel proposal"),
    }
}
