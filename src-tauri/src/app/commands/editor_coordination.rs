/// Opaque native-owned session identity plus a decimal revision. A reopened
/// project gets a fresh identity even when its name/path/manifest is identical.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EditorRevision {
    session_id: String,
    revision: String,
}

impl EditorRevision {
    fn fresh() -> Self {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let sequence = SEQUENCE
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                value.checked_add(1)
            })
            .expect("editor session identities exhausted");
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        Self {
            session_id: format!("{}-{nonce}-{sequence}", std::process::id()),
            revision: "0".into(),
        }
    }

    fn next(&self) -> Result<Self, String> {
        let next = self
            .revision
            .parse::<u64>()
            .ok()
            .and_then(|value| value.checked_add(1))
            .ok_or_else(|| "editor revision exhausted; reopen the project".to_owned())?;
        Ok(Self {
            session_id: self.session_id.clone(),
            revision: next.to_string(),
        })
    }

    fn require_current(&self, current: &Self) -> Result<(), String> {
        if self == current {
            Ok(())
        } else {
            Err("the project changed; regenerate the edit proposal".into())
        }
    }
}

/// Caller must hold state.20 from snapshot/validation through persistence,
/// history changes and this publication. Lock order: coordinator -> history ->
/// session. Network, dialogs and async waits never hold the coordinator.
fn make_revised_editor_session(
    app: &tauri::AppHandle,
    output_path: std::path::PathBuf,
    project: ProjectManifest,
    revision: EditorRevision,
) -> EditorSession {
    let mut session = make_editor_session(app, output_path, project);
    session.edit_revision = revision;
    session
}

/// Publish persistence before touching history. The application session is
/// published by the coordinated caller only after this returns successfully.
fn persist_editor_candidate(
    original: &ProjectManifest,
    candidate: &ProjectManifest,
    history: &mut EditorHistory,
    label: String,
    persist: impl FnOnce(&ProjectManifest) -> Result<(), String>,
) -> Result<bool, String> {
    candidate.validate().map_err(|error| error.to_string())?;
    if original == candidate {
        return Ok(false);
    }
    persist(candidate)?;
    history.push_undo(EditorHistoryEntry {
        project: original.clone(),
        label,
    });
    history.redo.clear();
    Ok(true)
}

#[cfg(test)]
mod editor_coordination_tests {
    use super::*;

    #[test]
    fn revisions_reject_old_edits_and_reopened_projects() {
        let original = EditorRevision::fresh();
        let changed = original.next().unwrap();
        assert_eq!(changed.session_id, original.session_id);
        assert_eq!(changed.revision, "1");
        assert!(original.require_current(&changed).is_err());
        assert!(changed.require_current(&changed).is_ok());
        assert!(changed.require_current(&EditorRevision::fresh()).is_err());
    }

    #[test]
    fn revision_wire_format_keeps_wide_integer_precision_and_rejects_overflow() {
        let token = EditorRevision {
            session_id: "test".into(),
            revision: u64::MAX.to_string(),
        };
        let bytes = serde_json::to_vec(&token).unwrap();
        assert_eq!(
            serde_json::from_slice::<EditorRevision>(&bytes).unwrap(),
            token
        );
        assert!(token.next().is_err());
        assert!(serde_json::from_str::<EditorRevision>(
            r#"{"session_id":"x","revision":"0","extra":true}"#
        )
        .is_err());
    }

    #[test]
    fn native_coordinator_serializes_independent_writers_without_lost_updates() {
        let state = Arc::new(AppState::default());
        let project = ProjectManifest::new("coordinator", 5.0, 30);
        *state.10.lock().unwrap() = Some(EditorSession {
            edit_revision: EditorRevision::fresh(),
            manifest_fingerprint: None,
            output_path: "test".into(),
            project,
            asset_paths: Vec::new(),
            source_aspect_ratio: None,
            recovery_notice: None,
        });
        let mut workers = Vec::new();
        for property in [
            kelios_project::VideoAdjustmentProperty::Brightness,
            kelios_project::VideoAdjustmentProperty::Contrast,
        ] {
            let state = state.clone();
            workers.push(std::thread::spawn(move || {
                let _mutation = state.20.lock().unwrap();
                let mut session = state.10.lock().unwrap();
                let active = session.as_mut().unwrap();
                active
                    .project
                    .apply_edit(EditOperation::SetVideoAdjustment {
                        property,
                        value: 20,
                    })
                    .unwrap();
                active.edit_revision = active.edit_revision.next().unwrap();
            }));
        }
        for worker in workers {
            worker.join().unwrap();
        }
        let session = state.10.lock().unwrap();
        let active = session.as_ref().unwrap();
        assert_eq!(active.edit_revision.revision, "2");
        assert_eq!(active.project.video_adjustments.brightness, 20);
        assert_eq!(active.project.video_adjustments.contrast, 20);
    }

    #[test]
    fn failed_persistence_preserves_history_and_success_is_one_undo_step() {
        let original = ProjectManifest::new("atomic-history", 5.0, 30);
        let mut candidate = original.clone();
        candidate
            .apply_edits(&[
                EditOperation::SetVideoAdjustment {
                    property: kelios_project::VideoAdjustmentProperty::Brightness,
                    value: 20,
                },
                EditOperation::SetVideoAdjustment {
                    property: kelios_project::VideoAdjustmentProperty::Contrast,
                    value: 15,
                },
            ])
            .unwrap();
        let mut history = EditorHistory::default();
        history.reset("project");
        assert!(persist_editor_candidate(
            &original,
            &candidate,
            &mut history,
            "Batch".into(),
            |_| Err("disk full".into())
        )
        .is_err());
        assert!(history.undo.is_empty() && history.redo.is_empty());
        let calls = AtomicU64::new(0);
        assert!(persist_editor_candidate(
            &original,
            &candidate,
            &mut history,
            "Batch".into(),
            |_| {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        )
        .unwrap());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(history.undo.len(), 1);
        let restored = history.restore_steps(candidate.clone(), true, 1).unwrap();
        assert_eq!(restored, original);
        assert_eq!(
            history.restore_steps(restored, false, 1).unwrap(),
            candidate
        );
        let size = history.undo.len();
        assert!(!persist_editor_candidate(
            &original,
            &original,
            &mut history,
            "No-op".into(),
            |_| { panic!("no-op must not write") }
        )
        .unwrap());
        assert_eq!(history.undo.len(), size);
    }
}
