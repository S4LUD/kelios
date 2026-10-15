#[derive(Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum EditorBatchStep {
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
    if let Err(e) = native_feature_access(&app).await.require(licensing::policy::Feature::AiEditing) { return OpResult::err(e); }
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

fn editor_alias(alias: &str) -> Result<(), String> {
    if alias.is_empty()
        || alias.len() > 64
        || !alias
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err("invalid symbolic edit reference".into());
    }
    Ok(())
}

fn editor_resolve_ref(
    reference: &mut String,
    aliases: &BTreeMap<String, String>,
) -> Result<(), String> {
    if let Some(alias) = reference.strip_prefix('@') {
        *reference = aliases
            .get(alias)
            .ok_or("unknown symbolic edit reference")?
            .clone();
    }
    Ok(())
}

fn compile_editor_steps(
    original: &ProjectManifest,
    steps: &[EditorBatchStep],
    id: &str,
    assets_folder: &str,
    render_text: impl Fn(&str) -> Result<Vec<u8>, String>,
    cancel: &AtomicBool,
) -> Result<(ProjectManifest, Vec<EditorStagedAsset>), String> {
    if steps.is_empty() || steps.len() > 100 {
        return Err("proposal must contain 1–100 steps".into());
    }
    let mut candidate = original.clone();
    let mut assets = Vec::new();
    let mut aliases = BTreeMap::new();
    // Ranges refer to the unchanged base timeline. Sort descending once, before
    // other edits, so ripple cuts cannot move a subsequent range's target.
    let mut ranges = Vec::new();
    for step in steps {
        if let EditorBatchStep::RemoveBaseRanges { ranges: selection } = step {
            ranges.extend(selection.iter().copied());
        }
    }
    if ranges.len() > 100 {
        return Err("too many removal ranges".into());
    }
    ranges.sort();
    if ranges
        .iter()
        .any(|&(a, b)| a >= b || b > original.duration_ticks)
        || ranges.windows(2).any(|pair| pair[0].1 > pair[1].0)
    {
        return Err("base removal ranges are invalid or overlap".into());
    }
    for &(start_ticks, end_ticks) in ranges.iter().rev() {
        if cancel.load(Ordering::Acquire) {
            return Err("edit preparation canceled".into());
        }
        candidate
            .apply_edit(EditOperation::DeleteRange {
                start_ticks,
                end_ticks,
            })
            .map_err(|e| e.to_string())?;
    }
    for (index, step) in steps.iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            return Err("edit preparation canceled".into());
        }
        match step {
            EditorBatchStep::RemoveBaseRanges { .. } => {}
            EditorBatchStep::Split {
                clip,
                timeline_ticks,
                right_alias,
            } => {
                editor_alias(right_alias)?;
                if aliases.contains_key(right_alias) {
                    return Err("duplicate symbolic reference".into());
                }
                let mut clip = clip.clone();
                editor_resolve_ref(&mut clip, &aliases)?;
                let track_index = candidate
                    .tracks
                    .iter()
                    .position(|t| t.clips.iter().any(|c| c.id == clip))
                    .ok_or("split clip unavailable")?;
                let before: std::collections::HashSet<_> = candidate.tracks[track_index]
                    .clips
                    .iter()
                    .map(|c| c.id.clone())
                    .collect();
                candidate
                    .apply_edit(EditOperation::Split {
                        clip_id: clip,
                        timeline_ticks: *timeline_ticks,
                    })
                    .map_err(|e| e.to_string())?;
                let right = candidate.tracks[track_index]
                    .clips
                    .iter()
                    .find(|c| !before.contains(&c.id))
                    .ok_or("split did not produce a right clip")?;
                aliases.insert(right_alias.clone(), right.id.clone());
            }
            EditorBatchStep::Text {
                text,
                timeline_ticks,
                alias,
                replace_clip,
            } => {
                editor_alias(alias)?;
                if aliases.contains_key(alias)
                    || text.trim().is_empty()
                    || text.chars().count() > 80
                    || text.chars().any(char::is_control)
                {
                    return Err("text or alias is invalid".into());
                }
                let bytes = render_text(&text_element_svg(text)?)?;
                let relative_path = format!("{assets_folder}/ai-{id}-{index}.png");
                editor_safe_relative(&relative_path)?;
                let asset_id = format!("asset-ai-{id}-{index}");
                let mut replacement = replace_clip.clone();
                if let Some(reference) = &mut replacement {
                    editor_resolve_ref(reference, &aliases)?;
                }
                let duration_ticks = if let Some(reference) = &replacement {
                    let old = candidate
                        .tracks
                        .iter()
                        .filter(|t| t.kind == TrackKind::Stickers)
                        .flat_map(|t| &t.clips)
                        .find(|c| &c.id == reference)
                        .and_then(|c| candidate.assets.iter().find(|a| a.id == c.asset_id))
                        .filter(|a| {
                            a.generated
                                && a.display_name
                                    .as_ref()
                                    .is_some_and(|n| n.starts_with("Text: "))
                        })
                        .ok_or("selected clip is not editable generated text")?;
                    old.duration_ticks
                } else {
                    candidate.duration_ticks
                };
                candidate.assets.push(ProjectAsset {
                    id: asset_id.clone(),
                    kind: AssetKind::Image,
                    display_name: Some(format!("Text: {}", text.trim())),
                    generated: true,
                    is_element: true,
                    relative_path: relative_path.clone(),
                    duration_ticks,
                    waveform: None,
                });
                if let Some(reference) = replacement {
                    let clip = candidate
                        .tracks
                        .iter_mut()
                        .flat_map(|t| &mut t.clips)
                        .find(|c| c.id == reference)
                        .ok_or("text clip unavailable")?;
                    clip.asset_id = asset_id;
                    aliases.insert(alias.clone(), reference);
                } else {
                    let before: std::collections::HashSet<_> = candidate
                        .tracks
                        .iter()
                        .flat_map(|t| &t.clips)
                        .map(|c| c.id.clone())
                        .collect();
                    candidate
                        .apply_edit(EditOperation::AddAssetToTimeline {
                            asset_id,
                            timeline_start_ticks: *timeline_ticks,
                            as_element: true,
                        })
                        .map_err(|e| e.to_string())?;
                    let placed = candidate
                        .tracks
                        .iter()
                        .flat_map(|t| &t.clips)
                        .find(|c| !before.contains(&c.id))
                        .ok_or("text did not create a timeline clip")?;
                    aliases.insert(alias.clone(), placed.id.clone());
                }
                assets.push(EditorStagedAsset {
                    relative_path,
                    bytes,
                });
            }
            EditorBatchStep::Shape {
                shape_kind,
                timeline_ticks,
                alias,
            } => {
                editor_alias(alias)?;
                if aliases.contains_key(alias) {
                    return Err("duplicate symbolic reference".into());
                }
                let (name, svg) =
                    editor_element_definition(shape_kind).ok_or("unsupported shape")?;
                let bytes = render_text(svg)?;
                let relative_path = format!("{assets_folder}/ai-{id}-{index}.png");
                editor_safe_relative(&relative_path)?;
                let asset_id = format!("asset-ai-{id}-{index}");
                candidate.assets.push(ProjectAsset {
                    id: asset_id.clone(),
                    kind: AssetKind::Image,
                    display_name: Some(name.into()),
                    generated: true,
                    is_element: true,
                    relative_path: relative_path.clone(),
                    duration_ticks: 5 * u64::from(candidate.timebase.ticks_per_second),
                    waveform: None,
                });
                let before: std::collections::HashSet<_> = candidate
                    .tracks
                    .iter()
                    .flat_map(|t| &t.clips)
                    .map(|c| c.id.clone())
                    .collect();
                candidate
                    .apply_edit(EditOperation::AddAssetToTimeline {
                        asset_id,
                        timeline_start_ticks: *timeline_ticks,
                        as_element: true,
                    })
                    .map_err(|e| e.to_string())?;
                let placed = candidate
                    .tracks
                    .iter()
                    .flat_map(|t| &t.clips)
                    .find(|c| !before.contains(&c.id))
                    .ok_or("shape did not produce a clip")?;
                aliases.insert(alias.clone(), placed.id.clone());
                assets.push(EditorStagedAsset {
                    relative_path,
                    bytes,
                });
            }
            EditorBatchStep::Edit { operation } => {
                let mut operation = operation.clone();
                if matches!(
                    operation,
                    EditOperation::SetTransition { .. } | EditOperation::SetClipSpeed { .. }
                ) {
                    return Err("transitions and single-clip speed are unavailable".into());
                }
                match &mut operation {
                    EditOperation::TrimStart { clip_id, .. }
                    | EditOperation::TrimEnd { clip_id, .. }
                    | EditOperation::Split { clip_id, .. }
                    | EditOperation::Move { clip_id, .. }
                    | EditOperation::MoveElementToTrack { clip_id, .. }
                    | EditOperation::DuplicateElement { clip_id }
                    | EditOperation::DuplicateAudio { clip_id }
                    | EditOperation::DuplicateVideo { clip_id }
                    | EditOperation::MoveAudioToTrack { clip_id, .. }
                    | EditOperation::TrimAudioToVideoEnd { clip_id }
                    | EditOperation::DeleteClip { clip_id }
                    | EditOperation::SetCrop { clip_id, .. }
                    | EditOperation::SetVisual { clip_id, .. }
                    | EditOperation::PatchCameraLayout { clip_id, .. }
                    | EditOperation::SetAudio { clip_id, .. }
                    | EditOperation::SetAudioFades { clip_id, .. }
                    | EditOperation::PatchAudioFades { clip_id, .. }
                    | EditOperation::SetElementVisual { clip_id, .. }
                    | EditOperation::PatchElementVisual { clip_id, .. } => {
                        editor_resolve_ref(clip_id, &aliases)?
                    }
                    _ => {}
                }
                candidate.apply_edit(operation).map_err(|e| e.to_string())?;
            }
        }
    }
    candidate.validate().map_err(|e| e.to_string())?;
    if cancel.load(Ordering::Acquire) {
        return Err("edit preparation canceled".into());
    }
    if serde_json::to_vec(&candidate)
        .map_err(|e| e.to_string())?
        .len()
        > MAX_EDITOR_MANIFEST_BYTES as usize
        || assets.iter().map(|a| a.bytes.len()).sum::<usize>() > MAX_TRANSACTION_PAYLOAD
    {
        return Err("candidate exceeds project/resource limits".into());
    }
    Ok((candidate, assets))
}

fn editor_changed_fields(
    before: &ProjectManifest,
    after: &ProjectManifest,
) -> Result<Vec<String>, String> {
    let before = serde_json::to_value(before).map_err(|e| e.to_string())?;
    let after = serde_json::to_value(after).map_err(|e| e.to_string())?;
    Ok(after
        .as_object()
        .ok_or("invalid candidate")?
        .iter()
        .filter(|(key, value)| before.get(*key) != Some(*value))
        .map(|(key, _)| key.clone())
        .collect())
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
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("proposal commands require the trusted Windows editor window");
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let _mutation = state.20.lock().unwrap();
        if !state.18.lock().unwrap().editor_active {
            return Err("open the editor before applying changes".into());
        }
        if recording_blocks_editor_actions(&state) {
            return Err("stop recording before applying changes".into());
        }
        let current = state
            .10
            .lock()
            .unwrap()
            .clone()
            .ok_or("no editor project is open")?;
        let store = editor_transaction_store(&app, Path::new(&current.output_path))?;
        let approval_hash = editor_digest(approval_token.as_bytes());
        if let Err(error) = store.recover() {
            let prepared = state.21.lock().unwrap().get(&proposal_id).cloned();
            if let Some(prepared) = prepared
                .filter(|p| p.approval_hash == approval_hash && p.candidate == current.project)
            {
                let payload = editor_transaction_payload(
                    &store,
                    Path::new(&current.output_path),
                    &prepared.candidate,
                )?;
                if store.manifest_hash()?.as_deref() == Some(&editor_digest(&payload)) {
                    let history = state.12.lock().unwrap();
                    return Ok(EditorProposalApplied {
                        receipt: EditorApplyReceipt::new(
                            proposal_id,
                            editor_candidate_digest(
                                &prepared.candidate,
                                &prepared.fingerprint,
                                prepared
                                    .assets
                                    .iter()
                                    .map(|a| (a.relative_path.as_str(), editor_digest(&a.bytes))),
                            )?,
                            approval_hash,
                            true,
                        )?,
                        session: current,
                        can_undo: !history.undo.is_empty(),
                        can_redo: !history.redo.is_empty(),
                        durable_receipt: false,
                    });
                }
            }
            return Err(error);
        }
        if let Some(receipt) = store.receipt(&proposal_id)? {
            if receipt.approval_hash != approval_hash || !receipt.committed {
                return Err("proposal is canceled or approval is invalid".into());
            }
            let history = state.12.lock().unwrap();
            return Ok(EditorProposalApplied {
                receipt,
                session: current,
                can_undo: !history.undo.is_empty(),
                can_redo: !history.redo.is_empty(),
                durable_receipt: true,
            });
        }
        let prepared = state
            .21
            .lock()
            .unwrap()
            .get(&proposal_id)
            .cloned()
            .ok_or("proposal unavailable; prepare it again")?;
        if prepared.store.manifest != store.manifest || prepared.store.assets != store.assets {
            return Err("project location changed; prepare the proposal again".into());
        }
        if prepared.approval_hash != approval_hash || prepared.created.elapsed().as_secs() >= 900 {
            return Err("approval invalid or expired".into());
        }
        prepared.revision.require_current(&current.edit_revision)?;
        if automatic==Some(true) {
            let scope=prepared.ai_scope.lock().unwrap();
            let snapshot=scope.as_ref().ok_or("automatic approval requires an AI request")?.auto_approval_generation;
            let mut policy=ai_edit_approval_state().lock().unwrap();load_ai_edit_approval(&app,&mut policy)?;
            require_ai_auto_approval(snapshot,&policy)?;
        }
        if let Some(scope)=prepared.ai_scope.lock().unwrap().as_ref() {
            if state.14.lock().unwrap().as_ref().is_some_and(|t|t.outcome.lock().unwrap().is_none()) {return Err("Finish or cancel export before applying an AI proposal.".into());}
            if scope.generation!=state.24.lock().unwrap().generation {return Err("AI configuration changed; prepare the proposal again".into());}
            let key=ai_connection::credentials::read(&state.24.lock().unwrap().credential_target()).map_err(|_|"secure credential unavailable")?.ok_or("AI credential removed")?;
            if key.fingerprint()!=scope.credential_fingerprint {return Err("AI credential changed; prepare the proposal again".into());}
        }
        if prepared.output_path != current.output_path || prepared.cancel.load(Ordering::Acquire) {
            return Err("proposal canceled or project changed".into());
        }
        let revision = current.edit_revision.next()?;
        let payload = editor_transaction_payload(
            &store,
            Path::new(&current.output_path),
            &prepared.candidate,
        )?;
        let manifest_hash = editor_digest(&payload);
        let outcome = store.commit(
            &prepared.id,
            &prepared.original,
            &prepared.candidate,
            &prepared.fingerprint,
            &prepared.approval_hash,
            payload,
            &prepared.assets,
            &prepared.cancel,
            |_| Ok(()),
        );
        // Receipt write failure after manifest publication is recoverable, not
        // permission to retry the edit. Resolve journal state before publishing.
        let (receipt, durable_receipt) = match outcome {
            Ok(receipt) => (receipt, true),
            Err(error) => {
                if store.manifest_hash()?.as_deref() == Some(&manifest_hash) {
                    let _ = store.recover();
                    match store.receipt(&prepared.id).ok().flatten() {
                        Some(receipt) if receipt.committed => (receipt, true),
                        _ => (
                            EditorApplyReceipt::new(
                                prepared.id.clone(),
                                editor_candidate_digest(
                                    &prepared.candidate,
                                    &prepared.fingerprint,
                                    prepared.assets.iter().map(|a| {
                                        (a.relative_path.as_str(), editor_digest(&a.bytes))
                                    }),
                                )?,
                                prepared.approval_hash.clone(),
                                true,
                            )?,
                            false,
                        ),
                    }
                } else {
                    store.recover()?;
                    return Err(error);
                }
            }
        };
        if !receipt.committed {
            return Err("transaction canceled before publication".into());
        }
        let mut history = state.12.lock().unwrap();
        history.ensure_project(&current.output_path);
        history.push_undo(EditorHistoryEntry {
            project: current.project,
            label: "Applied editor proposal".into(),
        });
        history.redo.clear();
        let session = make_revised_editor_session(
            &app,
            PathBuf::from(&prepared.output_path),
            prepared.candidate.clone(),
            revision,
        );
        *state.10.lock().unwrap() = Some(session.clone());
        if let Some(scope)=prepared.ai_scope.lock().unwrap().as_mut() {scope.applied_revision=Some(session.edit_revision.clone());}
        Ok::<_, String>(EditorProposalApplied {
            receipt,
            session,
            can_undo: true,
            can_redo: false,
            durable_receipt,
        })
    })
    .await;
    match result {
        Ok(Ok(value)) => OpResult::ok(value),
        Ok(Err(error)) => OpResult::err(error),
        Err(_) => OpResult::err("proposal application failed; reopen the project to recover"),
    }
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
