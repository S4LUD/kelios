use super::*;

pub(super) async fn apply_editor_proposal(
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
        if automatic == Some(true) {
            let scope = prepared.ai_scope.lock().unwrap();
            let snapshot = scope
                .as_ref()
                .ok_or("automatic approval requires an AI request")?
                .auto_approval_generation;
            let mut policy = ai_edit_approval_state().lock().unwrap();
            load_ai_edit_approval(&app, &mut policy)?;
            require_ai_auto_approval(snapshot, &policy)?;
        }
        if let Some(scope) = prepared.ai_scope.lock().unwrap().as_ref() {
            if state
                .14
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|t| t.outcome.lock().unwrap().is_none())
            {
                return Err("Finish or cancel export before applying an AI proposal.".into());
            }
            if scope.generation != state.24.lock().unwrap().generation {
                return Err("AI configuration changed; prepare the proposal again".into());
            }
            let key =
                ai_connection::credentials::read(&state.24.lock().unwrap().credential_target())
                    .map_err(|_| "secure credential unavailable")?
                    .ok_or("AI credential removed")?;
            if key.fingerprint() != scope.credential_fingerprint {
                return Err("AI credential changed; prepare the proposal again".into());
            }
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
        if let Some(scope) = prepared.ai_scope.lock().unwrap().as_mut() {
            scope.applied_revision = Some(session.edit_revision.clone());
            if let Some(quality)=&scope.style_export_quality {
                *BRAND_EXPORT_PREFERENCE.lock().unwrap()=Some((session.edit_revision.session_id.clone(),quality.clone()));
            }
        }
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
