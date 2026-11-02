use super::*;

fn ai_proposal(state: &AppState, id: &str) -> Result<Arc<EditorPreparedProposal>, String> {
    let p = state
        .21
        .lock()
        .unwrap()
        .get(id)
        .cloned()
        .ok_or("proposal unavailable")?;
    let generation = {
        let scope = p.ai_scope.lock().unwrap();
        scope.as_ref().ok_or("not an AI proposal")?.generation
    };
    ai_editor_guard(state, &p.revision, generation, &p.cancel)?;
    if p.created.elapsed().as_secs() >= 900 {
        return Err("proposal expired".into());
    }
    Ok(p)
}
pub(super) fn ai_changes(
    before: &ProjectManifest,
    after: &ProjectManifest,
    offset: usize,
    limit: usize,
) -> (usize, Vec<AiFieldChange>) {
    let before = serde_json::to_value(before).unwrap();
    let after = serde_json::to_value(after).unwrap();
    let mut total = 0;
    let mut page = Vec::new();
    fn diff(
        path: String,
        b: &serde_json::Value,
        a: &serde_json::Value,
        total: &mut usize,
        page: &mut Vec<AiFieldChange>,
        offset: usize,
        limit: usize,
    ) {
        if b == a {
            return;
        }
        if let (Some(b), Some(a)) = (b.as_object(), a.as_object()) {
            let keys: std::collections::BTreeSet<_> = b.keys().chain(a.keys()).collect();
            for key in keys {
                diff(
                    format!("{path}/{key}"),
                    b.get(key).unwrap_or(&serde_json::Value::Null),
                    a.get(key).unwrap_or(&serde_json::Value::Null),
                    total,
                    page,
                    offset,
                    limit,
                );
            }
            return;
        }
        if let (Some(b), Some(a)) = (b.as_array(), a.as_array()) {
            if b.iter()
                .chain(a)
                .all(|v| v.get("id").and_then(|v| v.as_str()).is_some())
            {
                let before: BTreeMap<_, _> =
                    b.iter().map(|v| (v["id"].as_str().unwrap(), v)).collect();
                let after: BTreeMap<_, _> =
                    a.iter().map(|v| (v["id"].as_str().unwrap(), v)).collect();
                let keys: std::collections::BTreeSet<_> =
                    before.keys().chain(after.keys()).collect();
                for id in keys {
                    diff(
                        format!("{path}/{id}"),
                        before.get(id).copied().unwrap_or(&serde_json::Value::Null),
                        after.get(id).copied().unwrap_or(&serde_json::Value::Null),
                        total,
                        page,
                        offset,
                        limit,
                    );
                }
                return;
            }
        }
        if *total >= offset && page.len() < limit {
            page.push(AiFieldChange {
                target: path.clone(),
                field: path.rsplit('/').next().unwrap_or("").into(),
                before: b.clone(),
                after: a.clone(),
            });
        }
        *total += 1;
    }
    diff(
        "project".into(),
        &before,
        &after,
        &mut total,
        &mut page,
        offset,
        limit,
    );
    (total, page)
}
fn ai_affected_tracks(before: &ProjectManifest, after: &ProjectManifest) -> Vec<(String, usize)> {
    let old: BTreeMap<_, _> = before.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
    let new: BTreeMap<_, _> = after.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
    let ids: std::collections::BTreeSet<_> = old.keys().chain(new.keys()).collect();
    ids.into_iter()
        .filter_map(|id| {
            let a = old.get(id).copied();
            let b = new.get(id).copied();
            let count = b.map_or(0, |t| {
                t.clips
                    .iter()
                    .filter(|c| a.is_none_or(|previous| !previous.clips.contains(c)))
                    .count()
            }) + a.map_or(0, |t| {
                t.clips
                    .iter()
                    .filter(|c| b.is_none_or(|next| !next.clips.iter().any(|n| n.id == c.id)))
                    .count()
            });
            (count > 0 || a.map(|t| t.muted) != b.map(|t| t.muted))
                .then(|| (b.or(a).unwrap().kind.stable_name().to_owned(), count))
        })
        .collect()
}
pub(super) async fn get_ai_proposal_review(
    proposal_id: String,
    offset: usize,
    limit: usize,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<AiReview> {
    if !editor_proposal_caller_allowed(&window) || limit == 0 || limit > 20 || offset > 1_000_000 {
        return OpResult::err("invalid review request");
    }
    match tauri::async_runtime::spawn_blocking(move || {
        let state:State<AppState>=app.state();let p={let _mutation=state.20.lock().unwrap();ai_proposal(&state,&proposal_id)?};
        let (total,changes)=ai_changes(&p.original,&p.candidate,offset,limit);
        let source=p.original.recording_source_asset_id.as_ref().and_then(|id|p.original.assets.iter().find(|a|&a.id==id)).or_else(||p.original.assets.iter().find(|a|a.kind==AssetKind::Video));
        let dims=source.and_then(|s|editor_scoped_path(&p.store.assets,&s.relative_path,false).ok()).and_then(|path|kelios_encode::probe_media(&path).ok()).and_then(|p|p.width.zip(p.height));
        let affected_tracks=ai_affected_tracks(&p.original,&p.candidate);
        let evidence_warning=if p.ai_scope.lock().unwrap().as_ref().is_some_and(|scope|scope.analyzed){"Only explicitly approved range evidence was supplied; inference is not verified cleanup."}else{"Metadata-only request: no frame/audio analysis was performed."};
        Ok::<_,String>(AiReview {changes,total,offset,before_duration:p.original.pause_map().output_duration_ticks.to_string(),after_duration:p.candidate.pause_map().output_duration_ticks.to_string(),generated_assets:p.assets.len(),before_canvas:dims.map(|(w,h)|p.original.output_canvas.dimensions(w,h)),after_canvas:dims.map(|(w,h)|p.candidate.output_canvas.dimensions(w,h)),affected_tracks,warnings:vec!["Original media remains unchanged. Apply is one Undo step; Undo history is session-only.","Source-owned camera, mic/system audio, cursor, drawings and zoom follow primary timeline edits.",evidence_warning]})
    }).await {Ok(Ok(v))=>OpResult::ok(v),Ok(Err(e))=>OpResult::err(e),Err(_)=>OpResult::err("Review failed")}
}
pub(super) async fn get_ai_proposal_preview(
    proposal_id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<EditorSession> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted editor required");
    }
    match tauri::async_runtime::spawn_blocking(move || {
        use base64::Engine as _;
        let state: State<AppState> = app.state();
        let _mutation = state.20.lock().unwrap();
        let p = ai_proposal(&state, &proposal_id)?;
        let mut session = state.10.lock().unwrap().clone().ok_or("editor closed")?;
        session.project = p.candidate.clone();
        for generated in &p.assets {
            if generated.bytes.len() > MAX_TRANSACTION_PAYLOAD
                || !generated.bytes.starts_with(b"\x89PNG\r\n\x1a\n")
            {
                return Err("invalid generated preview image".into());
            }
            let asset = session
                .project
                .assets
                .iter()
                .find(|a| a.relative_path == generated.relative_path)
                .ok_or("preview asset unavailable")?;
            session.asset_paths.push(EditorAssetPath {
                asset_id: asset.id.clone(),
                path: format!(
                    "data:image/png;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(&generated.bytes)
                ),
                thumbnail_path: None,
            });
        }
        Ok::<_, String>(session)
    })
    .await
    {
        Ok(Ok(v)) => OpResult::ok(v),
        Ok(Err(e)) => OpResult::err(e),
        Err(_) => OpResult::err("Comparison preview failed"),
    }
}
pub(super) async fn undo_ai_editor_proposal(
    proposal_id: String,
    expected_revision: EditorRevision,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<EditorSession> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted editor required");
    }
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let _mutation = state.20.lock().unwrap();
        let current = state.10.lock().unwrap().clone().ok_or("editor closed")?;
        expected_revision.require_current(&current.edit_revision)?;
        ai_editor_guard_without_config(&state, &expected_revision)?;
        if state
            .14
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|t| t.outcome.lock().unwrap().is_none())
        {
            return Err("Finish export before undoing an AI proposal.".into());
        }
        let p = state
            .21
            .lock()
            .unwrap()
            .get(&proposal_id)
            .cloned()
            .ok_or("proposal unavailable")?;
        if p.ai_scope
            .lock()
            .unwrap()
            .as_ref()
            .is_none_or(|scope| scope.applied_revision.as_ref() != Some(&expected_revision))
        {
            return Err(
                "This is no longer the latest applied proposal; use normal History.".into(),
            );
        }
        let result = restore_editor_history_steps_locked(true, 1, app.clone(), &state);
        if !result.ok {
            return Err(result.error.unwrap_or("Undo failed".into()));
        }
        let session = state
            .10
            .lock()
            .unwrap()
            .clone()
            .ok_or("editor closed".to_owned());
        session
    })
    .await
    {
        Ok(Ok(v)) => OpResult::ok(v),
        Ok(Err(e)) => OpResult::err(e),
        Err(_) => OpResult::err("Undo failed"),
    }
}
