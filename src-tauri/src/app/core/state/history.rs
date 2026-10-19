use super::*;

impl EditorHistory {
    pub(super) fn rename_project(&mut self,from:&str,to:&str,name:&str,asset_rename:Option<(&str,&str)>) {
        if self.output_path!=from {self.reset(to);return;}
        self.output_path=to.to_owned();
        for entry in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            entry.project.project_id=name.to_owned();
            if let Some((old,new))=asset_rename {
                for asset in &mut entry.project.assets {
                    if asset.relative_path==old {asset.relative_path=new.to_owned();}
                }
            }
        }
    }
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

#[cfg(test)]
mod rename_tests {
    use super::*;
    #[test]
    fn rename_preserves_both_history_stacks_and_updates_source_paths() {
        let mut project=ProjectManifest::new("old",2.0,30);
        project.add_recording_track(kelios_project::TrackKind::Screen,"old.mp4");
        let entry=EditorHistoryEntry {project,label:"Changed canvas".into()};
        let mut history=EditorHistory {output_path:"old.mp4".into(),undo:vec![entry.clone()],redo:vec![entry]};
        history.rename_project("old.mp4","new.mp4","new",Some(("old.mp4","new.mp4")));
        assert_eq!(history.output_path,"new.mp4");assert_eq!((history.undo.len(),history.redo.len()),(1,1));
        for entry in history.undo.iter().chain(&history.redo) {
            assert_eq!(entry.project.project_id,"new");assert_eq!(entry.project.assets[0].relative_path,"new.mp4");
            assert_eq!(entry.label,"Changed canvas");
        }
        history.rename_project("unrelated","another","another",None);
        assert!(history.undo.is_empty()&&history.redo.is_empty());
    }
}

fn push_bounded_history(history: &mut Vec<EditorHistoryEntry>, entry: EditorHistoryEntry) {
    if history.len() == MAX_EDITOR_HISTORY {
        history.remove(0);
    }
    history.push(entry);
}
