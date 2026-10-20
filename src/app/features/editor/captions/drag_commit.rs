use super::*;

impl CaptionDrag {
    pub(super) fn owns_session(&self, session: Option<&EditorSessionInfo>) -> bool {
        session.is_some_and(|current| {
            current.output_path == self.owner && current.native_session_id() == self.native
        })
    }

    pub(super) fn matches_project(&self, session: Option<&EditorSessionInfo>) -> bool {
        self.owns_session(session)
            && session.is_some_and(|current| {
                current.edit_revision == self.revision && current.project == *self.project
            })
    }
}

/// Keep the visual drop until the authoritative project has replaced the old
/// project. Caption moves retain their existing overlap, snapping and timing
/// rules; routing them through group-move bounds would forbid crossing captions.
pub(super) fn submit(
    mut dragging: Signal<Option<CaptionDrag>>,
    mut saving: Signal<bool>,
    mut session: Signal<Option<EditorSessionInfo>>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
) {
    let Some(mut drag) = dragging.peek().clone() else {
        return;
    };
    if drag.committing {
        return;
    }
    if busy() || !drag.matches_project(session.peek().as_ref()) {
        dragging.set(None);
        return;
    }
    drag.committing = true;
    drag.snap = None;
    dragging.set(Some(drag.clone()));
    saving.set(true);
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        let _transaction = wait_for_editor_edits().await;
        let result = async {
            if !drag.matches_project(session.peek().as_ref()) {
                return Err("The project changed. Move the caption again.".to_owned());
            }
            let current = serde_wasm_bindgen::from_value::<Option<EditorSessionInfo>>(
                invoke("get_editor_session", JsValue::NULL).await,
            )
            .map_err(|_| "Could not check the current project.".to_owned())?
            .ok_or_else(|| "Open the project again before moving this caption.".to_owned())?;
            // Native revisions may advance while an earlier queued edit saves.
            // Compare actual project content, then submit that fresh revision.
            if !drag.owns_session(Some(&current)) || current.project != *drag.project {
                return Err("The project changed. Move the caption again.".to_owned());
            }
            if !drag.matches_project(session.peek().as_ref()) {
                return Err("The project changed. Move the caption again.".to_owned());
            }
            let args = serde_wasm_bindgen::to_value(&serde_json::json!({
                "operation": EditOperation::SetCaptionTiming {
                    segment_id: drag.id.clone(),
                    start_ticks: drag.next_start,
                    end_ticks: drag.next_end,
                },
                "expectedOutputPath": drag.owner.clone(),
                "expectedSessionId": drag.native.clone(),
                "expectedRevision": current.edit_revision,
            }))
            .map_err(|_| "Could not prepare the caption move.".to_owned())?;
            let response = serde_wasm_bindgen::from_value::<EditorEditResp>(
                invoke("apply_editor_edit", args).await,
            )
            .map_err(|_| "Could not read the caption save response.".to_owned())?;
            if !response.ok {
                return Err(response.error.unwrap_or_else(|| "Could not move the caption.".into()));
            }
            response.data.ok_or_else(|| "Could not read the saved caption.".to_owned())
        }
        .await;

        // Never install a late response into another project (including a
        // reopened project at the same path with a different native session).
        if drag.matches_project(session.peek().as_ref()) {
            match result {
                Ok(result) => {
                    if let Some(current) = session.write().as_mut() {
                        current.project = result.project;
                    }
                    can_undo.set(result.can_undo);
                    can_redo.set(result.can_redo);
                }
                Err(message) => error.set(message),
            }
        }
        // Success: render confirmed timing. Failure: render unchanged timing.
        // Both happen only after the save has resolved, never on pointer release.
        dragging.set(None);
        saving.set(false);
        busy.set(false);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (CaptionDrag, EditorSessionInfo) {
        let project = ProjectManifest::new("caption-drop", 10.0, 30);
        let current = EditorSessionInfo {
            edit_revision: Some(EditorRevisionInfo { session_id: "session-a".into(), revision: "1".into() }),
            output_path: "caption-drop.mp4".into(), project: project.clone(),
            asset_paths: Vec::new(), source_aspect_ratio: None, recovery_notice: None,
        };
        let drag = CaptionDrag {
            id: "caption-a".into(), pointer: 1, x: 0.0, width: 100.0,
            mode: 0, active: true, start: 0, end: 1_000_000,
            next_start: 2_000_000, next_end: 3_000_000, lower: 0, upper: 10_000_000,
            revision: current.edit_revision.clone(), snap: None, valid: true, committing: false,
            owner: current.output_path.clone(), native: current.native_session_id(),
            project: std::rc::Rc::new(project),
        };
        (drag, current)
    }

    #[test]
    fn late_caption_drop_cannot_target_another_or_reopened_project() {
        let (drag, mut current) = fixture();
        assert!(drag.matches_project(Some(&current)));
        assert!(!drag.owns_session(None));
        current.output_path = "different.mp4".into();
        assert!(!drag.owns_session(Some(&current)));
        current.output_path = drag.owner.clone();
        current.edit_revision.as_mut().unwrap().session_id = "reopened-session".into();
        assert!(!drag.owns_session(Some(&current)));
    }

    #[test]
    fn stale_revision_or_changed_content_cannot_accept_a_caption_response() {
        let (drag, mut current) = fixture();
        current.edit_revision.as_mut().unwrap().revision = "2".into();
        assert!(drag.owns_session(Some(&current)));
        assert!(!drag.matches_project(Some(&current)));
        current.edit_revision = drag.revision.clone();
        current.project.duration_ticks += 1;
        assert!(!drag.matches_project(Some(&current)));
    }
}
