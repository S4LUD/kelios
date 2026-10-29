/// A newly reserved folder is removed only while empty. Never recursively
/// delete a path that another process might have added files to.
struct NewProjectFolder {
    path: std::path::PathBuf,
    published: bool,
}
impl Drop for NewProjectFolder {
    fn drop(&mut self) {
        if !self.published { let _ = std::fs::remove_dir(&self.path); }
    }
}

fn create_blank_editor_project(root: &std::path::Path) -> Result<std::path::PathBuf, String> {
    std::fs::create_dir_all(root).map_err(|error|format!("Could not create the project library: {error}"))?;
    let root=root.canonicalize().map_err(|error|format!("Could not open the project library: {error}"))?;
    let path=root.join(format!("project-{}",uuid::Uuid::new_v4()));
    // Exclusive reservation, not create_dir_all: an existing folder is never reused.
    std::fs::create_dir(&path).map_err(|error|format!("Could not reserve a new project: {error}"))?;
    let mut folder=NewProjectFolder {path,published:false};
    let project=ProjectManifest::blank("Untitled project");
    let bytes=kelios_project::encode_manifest(&project).map_err(|error|format!("Could not prepare the project: {error}"))?;
    let mut file=tempfile::NamedTempFile::new_in(&folder.path).map_err(|error|format!("Could not prepare the project file: {error}"))?;
    std::io::Write::write_all(&mut file,&bytes).map_err(|error|format!("Could not write the project: {error}"))?;
    file.as_file().sync_all().map_err(|error|format!("Could not save the project: {error}"))?;
    file.persist_noclobber(folder.path.join("project.json")).map_err(|error|format!("Could not publish the project: {error}"))?;
    folder.published=true;
    Ok(folder.path.clone())
}

/// Returns a durably saved project path. Opening it uses the existing editor
/// loading flow; creating a project never replaces an active editor session.
#[tauri::command]
async fn create_editor_project(app:tauri::AppHandle,window:tauri::WebviewWindow)->OpResult<String> {
    if !editor_proposal_caller_allowed(&window) {return OpResult::err("Trusted main window required.");}
    match tauri::async_runtime::spawn_blocking(move|| {
        let state=app.state::<AppState>();
        let _mutation=state.20.lock().unwrap();
        if state.0.lock().unwrap().is_some()
            || RECORDING_START_IN_PROGRESS.load(Ordering::Acquire)
            || RECORDING_STORAGE.lock().unwrap().is_some() {
            return OpResult::err("Finish recording or saving before creating a project.");
        }
        match create_blank_editor_project(&default_out_dir(&app)) {
            Ok(path)=>OpResult::ok(path.to_string_lossy().into_owned()),
            Err(error)=>OpResult::err(error),
        }
    }).await {
        Ok(result)=>result,
        Err(_)=>OpResult::err("The project could not be created. Refresh Projects before trying again."),
    }
}

#[cfg(test)]
mod blank_editor_project_tests {
    use super::*;
    #[test]
    fn creates_distinct_saved_projects_without_capture_or_placeholder_media() {
        let temp=tempfile::tempdir().unwrap();
        let root=temp.path().join("library");
        let a=create_blank_editor_project(&root).unwrap();
        let b=create_blank_editor_project(&root).unwrap();
        assert_ne!(a,b);
        for path in [a,b] {
            let (reopened,project)=read_editor_project(&path).unwrap();
            assert_eq!(reopened,path);
            assert_eq!(project.project_id,"Untitled project");
            assert_eq!(project.duration_ticks,0);
            assert!(!project.has_timeline_content());
            assert!(project.assets.is_empty());
            assert_eq!(project.tracks[0].kind,TrackKind::Screen);
            assert_eq!(std::fs::read_dir(path).unwrap().count(),1);
        }
    }
    #[test]
    fn invalid_library_leaves_existing_files_unchanged() {
        let temp=tempfile::tempdir().unwrap();
        let file=temp.path().join("not-a-directory");
        std::fs::write(&file,b"keep this").unwrap();
        assert!(create_blank_editor_project(&file).is_err());
        assert_eq!(std::fs::read(file).unwrap(),b"keep this");
        assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(),1);
    }
    #[test]
    fn cleanup_never_removes_files_added_to_a_reserved_folder() {
        let temp=tempfile::tempdir().unwrap();
        let path=temp.path().join("reserved");std::fs::create_dir(&path).unwrap();
        let guard=NewProjectFolder {path:path.clone(),published:false};
        std::fs::write(path.join("keep.txt"),b"keep").unwrap();
        drop(guard);
        assert_eq!(std::fs::read(path.join("keep.txt")).unwrap(),b"keep");
    }
}
