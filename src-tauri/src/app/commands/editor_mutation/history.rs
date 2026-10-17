use super::*;

pub(super) fn editor_history_snapshot(state: State<AppState>) -> EditorHistoryState {
    let _mutation = state.20.lock().unwrap();
    let Some(session) = state.10.lock().unwrap().clone() else {
        return EditorHistoryState {
            can_undo: false,
            can_redo: false,
            undo: Vec::new(),
            redo: Vec::new(),
        };
    };
    let mut history = state.12.lock().unwrap();
    history.ensure_project(&session.output_path);
    EditorHistoryState::from(&*history)
}

pub(super) fn restore_editor_history(
    undo: bool,
    app: &tauri::AppHandle,
    state: &State<AppState>,
) -> OpResult<EditorEditResult> {
    let _mutation = state.20.lock().unwrap();
    let current = match state.10.lock().unwrap().clone() {
        Some(session) => session,
        None => return OpResult::err("no editor project is open"),
    };
    let revision = match current.edit_revision.next() {
        Ok(revision) => revision,
        Err(error) => return OpResult::err(error),
    };
    let mut history = state.12.lock().unwrap();
    history.ensure_project(&current.output_path);
    let target = if undo {
        history.undo.pop()
    } else {
        history.redo.pop()
    };
    let Some(target) = target else {
        return OpResult::err(if undo {
            "there is nothing to undo"
        } else {
            "there is nothing to redo"
        });
    };
    let output_path = std::path::PathBuf::from(&current.output_path);
    if let Err(error) = persist_editor_project(app, &output_path, &target.project) {
        if undo {
            history.undo.push(target);
        } else {
            history.redo.push(target);
        }
        return OpResult::err(error);
    }
    let label = target.label.clone();
    if undo {
        history.push_redo(EditorHistoryEntry {
            project: current.project,
            label,
        });
    } else {
        history.push_undo(EditorHistoryEntry {
            project: current.project,
            label,
        });
    }
    let result = EditorEditResult {
        project: target.project.clone(),
        can_undo: !history.undo.is_empty(),
        can_redo: !history.redo.is_empty(),
    };
    *state.10.lock().unwrap() = Some(make_revised_editor_session(
        app,
        output_path,
        target.project,
        revision,
    ));
    OpResult::ok(result)
}

pub(super) fn restore_editor_history_steps_blocking(
    undo: bool,
    steps: usize,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<EditorEditResult> {
    let _mutation = state.20.lock().unwrap();
    restore_editor_history_steps_locked(undo, steps, app, &state)
}
pub(super) fn restore_editor_history_steps_locked(
    undo: bool,
    steps: usize,
    app: tauri::AppHandle,
    state: &AppState,
) -> OpResult<EditorEditResult> {
    if steps == 0 || steps > MAX_EDITOR_HISTORY {
        return OpResult::err("invalid history restore point");
    }
    let current = match state.10.lock().unwrap().clone() {
        Some(session) => session,
        None => return OpResult::err("no editor project is open"),
    };
    let revision = match current.edit_revision.next() {
        Ok(revision) => revision,
        Err(error) => return OpResult::err(error),
    };
    let mut history_guard = state.12.lock().unwrap();
    history_guard.ensure_project(&current.output_path);
    let mut candidate = history_guard.clone();
    let Some(project) = candidate.restore_steps(current.project, undo, steps) else {
        return OpResult::err("the selected history point is no longer available");
    };
    let output_path = std::path::PathBuf::from(&current.output_path);
    if let Err(error) = persist_editor_project(&app, &output_path, &project) {
        return OpResult::err(error);
    }
    let result = EditorEditResult {
        project: project.clone(),
        can_undo: !candidate.undo.is_empty(),
        can_redo: !candidate.redo.is_empty(),
    };
    *history_guard = candidate;
    *state.10.lock().unwrap() = Some(make_revised_editor_session(
        &app,
        output_path,
        project,
        revision,
    ));
    OpResult::ok(result)
}
