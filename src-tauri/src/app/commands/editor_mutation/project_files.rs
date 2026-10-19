use super::*;

pub(super) fn validated_editor_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(String::from("project name cannot be empty"));
    }
    if name.chars().count() > 128 {
        return Err(String::from("project name must be 128 characters or fewer"));
    }
    if name == "."
        || name == ".."
        || name.ends_with('.')
        || name.ends_with(' ')
        || name
            .chars()
            .any(|character| character.is_control() || r#"<>:\/|?*"#.contains(character))
    {
        return Err(String::from(
            "project name contains characters that cannot be used in a file name",
        ));
    }
    #[cfg(windows)]
    {
        let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
        let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || stem
                .strip_prefix("COM")
                .or_else(|| stem.strip_prefix("LPT"))
                .and_then(|suffix| suffix.parse::<u8>().ok())
                .is_some_and(|number| (1..=9).contains(&number));
        if reserved {
            return Err(String::from("project name is reserved by Windows"));
        }
    }
    Ok(name.to_owned())
}

pub(super) fn rename_editor_project_blocking(
    name: String,
    expected_revision:EditorRevision,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<EditorSession> {
    let _mutation = state.20.lock().unwrap();
    let name = match validated_editor_name(&name) {
        Ok(name) => name,
        Err(error) => return OpResult::err(error),
    };
    let current = match state.10.lock().unwrap().clone() {
        Some(session) => session,
        None => return OpResult::err("no editor project is open"),
    };
    if expected_revision!=current.edit_revision {
        return OpResult::err("The project changed before its name could be saved. Try again.");
    }
    if state.14.lock().unwrap().as_ref().is_some_and(|task|task.outcome.lock().unwrap().is_none()) {
        return OpResult::err("Finish or cancel the export before renaming a project.");
    }
    let revision = match current.edit_revision.next() {
        Ok(revision) => revision,
        Err(error) => return OpResult::err(error),
    };
    let recordings_root = match default_out_dir(&app).canonicalize() {
        Ok(root) => root,
        Err(error) => return OpResult::err(format!("could not open recordings folder: {error}")),
    };
    let source = match std::path::PathBuf::from(&current.output_path).canonicalize() {
        Ok(path) if path!=recordings_root&&path.starts_with(&recordings_root) => path,
        Ok(_) => return OpResult::err("project is outside the Kelios recordings folder"),
        Err(error) => return OpResult::err(format!("project is unavailable: {error}")),
    };
    let Some(parent) = source.parent() else {
        return OpResult::err("project path has no parent folder");
    };
    if let Err(error) = recover_editor_transactions(&app, &source) {
        return OpResult::err(error);
    }
    if let Err(error) = protect_active_recording_path(&source) {
        return OpResult::err(error);
    }
    let mut project = current.project;
    project.project_id = name.clone();

    let destination = if source.is_dir() {
        parent.join(&name)
    } else {
        let Some(extension) = source.extension().and_then(|extension| extension.to_str()) else {
            return OpResult::err("recording has no supported file extension");
        };
        parent.join(format!("{name}.{extension}"))
    };
    if source == destination {
        if let Err(error) = persist_editor_project(&app, &source, &project) {
            return OpResult::err(error);
        }
        let session = make_revised_editor_session(&app, source, project, revision);
        state.12.lock().unwrap().rename_project(&current.output_path,&session.output_path,&name,None);
        *state.10.lock().unwrap() = Some(session.clone());
        return OpResult::ok(session);
    }
    if destination.exists() {
        return OpResult::err("another recording or project already uses that name");
    }
    if let Err(error) = protect_active_recording_path(&destination) {
        return OpResult::err(error);
    }

    let mut asset_rename=None;
    if !source.is_dir() {
        let Some(filename) = destination
            .file_name()
            .and_then(|filename| filename.to_str())
        else {
            return OpResult::err("new recording filename is not valid Unicode");
        };
        asset_rename=source.file_name().and_then(|name|name.to_str()).map(|old|(old.to_owned(),filename.to_owned()));
        for asset in &mut project.assets {
            if asset.relative_path
                == source
                    .file_name()
                    .and_then(|filename| filename.to_str())
                    .unwrap_or_default()
            {
                asset.relative_path = filename.to_owned();
            }
        }
    }
    if let Err(error) = std::fs::rename(&source, &destination) {
        return OpResult::err(format!("could not rename project: {error}"));
    }
    if let Err(error) = persist_editor_project(&app, &destination, &project) {
        let _ = std::fs::rename(&destination, &source);
        return OpResult::err(error);
    }

    let session = make_revised_editor_session(&app, destination, project, revision);
    state.12.lock().unwrap().rename_project(&current.output_path,&session.output_path,&name,asset_rename.as_ref().map(|(old,new)|(old.as_str(),new.as_str())));
    *state.10.lock().unwrap() = Some(session.clone());
    OpResult::ok(session)
}

pub(super) fn write_editor_project_manifest(
    project_root: &std::path::Path,
    project: &ProjectManifest,
) -> Result<(), String> {
    let manifest_path = project_root.join("project.json");
    let bytes = kelios_project::encode_manifest(project)
        .map_err(|error| format!("could not encode editor project: {error}"))?;
    if bytes.len() as u64 > MAX_EDITOR_MANIFEST_BYTES {
        return Err("project exceeds the supported manifest size".into());
    }
    let temporary = project_root.join(format!("project.{}.tmp", std::process::id()));
    let mut file = std::fs::File::create(&temporary)
        .map_err(|error| format!("could not create editor project update: {error}"))?;
    std::io::Write::write_all(&mut file, &bytes)
        .map_err(|error| format!("could not write editor project update: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("could not flush editor project update: {error}"))?;
    drop(file);

    let previous = project_root.join("project.previous.json");
    if previous.exists() {
        std::fs::remove_file(&previous)
            .map_err(|error| format!("could not rotate editor project backup: {error}"))?;
    }
    std::fs::rename(&manifest_path, &previous)
        .map_err(|error| format!("could not back up editor project: {error}"))?;
    if let Err(error) = std::fs::rename(&temporary, &manifest_path) {
        let _ = std::fs::rename(&previous, &manifest_path);
        return Err(format!("could not publish editor project update: {error}"));
    }
    Ok(())
}

pub(super) fn persist_editor_project(
    app: &tauri::AppHandle,
    output_path: &std::path::Path,
    project: &ProjectManifest,
) -> Result<(), String> {
    protect_active_recording_path(output_path)?;
    let store = editor_transaction_store(app, output_path)?;
    let _lease = store.lock()?;
    store.recover_locked()?;
    let state: State<AppState> = app.state();
    if let Some(active) = state
        .10
        .lock()
        .unwrap()
        .as_ref()
        .filter(|s| s.output_path == output_path.to_string_lossy())
    {
        if active.manifest_fingerprint != store.manifest_hash()? {
            return Err("project file changed externally; reopen it before saving edits".into());
        }
    }
    project
        .validate()
        .map_err(|error| format!("edited project is invalid: {error}"))?;
    if output_path.is_dir() {
        write_editor_project_manifest(output_path, project)
    } else {
        write_combined_project_cache(app, output_path, project)
    }
}
