use super::*;

impl EditorHistory {
    pub(super) fn reset(&mut self, output_path: &str) {
        self.output_path.clear();
        self.output_path.push_str(output_path);
        self.undo.clear();
        self.redo.clear();
    }

    pub(super) fn ensure_project(&mut self, output_path: &str) {
        if self.output_path != output_path {
            self.reset(output_path);
        }
    }

    pub(super) fn push_undo(&mut self, entry: EditorHistoryEntry) {
        push_bounded_history(&mut self.undo, entry);
    }

    pub(super) fn push_redo(&mut self, entry: EditorHistoryEntry) {
        push_bounded_history(&mut self.redo, entry);
    }

    pub(super) fn restore_steps(
        &mut self,
        mut current: ProjectManifest,
        undo: bool,
        steps: usize,
    ) -> Option<ProjectManifest> {
        for _ in 0..steps {
            let target = if undo {
                self.undo.pop()
            } else {
                self.redo.pop()
            }?;
            let reverse = EditorHistoryEntry {
                project: current,
                label: target.label,
            };
            current = target.project;
            if undo {
                self.push_redo(reverse);
            } else {
                self.push_undo(reverse);
            }
        }
        Some(current)
    }
}

fn push_bounded_history(history: &mut Vec<EditorHistoryEntry>, entry: EditorHistoryEntry) {
    if history.len() == MAX_EDITOR_HISTORY {
        history.remove(0);
    }
    history.push(entry);
}
