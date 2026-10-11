const MAX_EDITOR_MANIFEST_BYTES: u64 = kelios_project::MAX_PROJECT_MANIFEST_BYTES as u64;
const MAX_EDITOR_DOCUMENT_BYTES: u64 = kelios_project::MAX_PROJECT_CACHE_BYTES as u64;

fn read_manifest_candidate(
    path: &std::path::Path,
    legacy_project_id: &str,
) -> Result<ProjectManifest, String> {
    let metadata = path
        .metadata()
        .map_err(|error| format!("could not inspect {}: {error}", path.display()))?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_EDITOR_MANIFEST_BYTES {
        return Err(format!("{} is missing, empty, or too large", path.display()));
    }
    // Bound the actual read too: a file may grow after the metadata check.
    let bytes = editor_read_bounded(path, MAX_EDITOR_MANIFEST_BYTES)
        .map_err(|error| format!("could not read {}: {error}", path.display()))?;
    decode_manifest(&bytes, legacy_project_id)
        .map_err(|error| format!("{} is invalid: {error}", path.display()))
}

fn recovery_candidates(project_root: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut candidates = Vec::new();
    let previous = project_root.join("project.previous.json");
    if previous.is_file() {
        candidates.push(previous);
    }
    if let Ok(entries) = std::fs::read_dir(project_root) {
        candidates.extend(entries.flatten().filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            (path.is_file() && name.starts_with("project.") && name.ends_with(".tmp"))
                .then_some(path)
        }));
    }
    candidates.sort_by_key(|path| {
        std::cmp::Reverse(
            path.metadata()
                .and_then(|metadata| metadata.modified())
                .unwrap_or(std::time::UNIX_EPOCH),
        )
    });
    candidates
}

fn publish_recovered_manifest(
    project_root: &std::path::Path,
    project: &ProjectManifest,
) -> Result<(), String> {
    let manifest = project_root.join("project.json");
    let temporary = project_root.join(format!("project.recovery.{}.tmp", std::process::id()));
    let bytes = kelios_project::encode_manifest(project)
        .map_err(|error| format!("could not encode recovered project: {error}"))?;
    let mut file = std::fs::File::create(&temporary)
        .map_err(|error| format!("could not create recovered manifest: {error}"))?;
    std::io::Write::write_all(&mut file, &bytes)
        .map_err(|error| format!("could not write recovered manifest: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("could not flush recovered manifest: {error}"))?;
    drop(file);
    if manifest.exists() {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let corrupt = project_root.join(format!("project.corrupt.{timestamp}.json"));
        std::fs::rename(&manifest, corrupt)
            .map_err(|error| format!("could not preserve corrupt manifest: {error}"))?;
    }
    std::fs::rename(&temporary, &manifest)
        .map_err(|error| format!("could not publish recovered manifest: {error}"))?;
    let _ = std::fs::write(
        project_root.join(".kelios-recovery-notice"),
        "Kelios recovered this project from its newest valid autosave after the primary project file became unavailable or invalid.",
    );
    Ok(())
}

fn take_project_recovery_notice(project_root: &std::path::Path) -> Option<String> {
    let path = project_root.join(".kelios-recovery-notice");
    let notice = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(path);
    Some(notice)
}

fn read_or_recover_manifest(
    project_root: &std::path::Path,
    legacy_project_id: &str,
) -> Result<ProjectManifest, String> {
    let manifest = project_root.join("project.json");
    // Exceeding the resource policy is not evidence of corruption. Never
    // replace an oversized primary with an older backup merely to fit it.
    if manifest.metadata().is_ok_and(|metadata| metadata.len() > MAX_EDITOR_MANIFEST_BYTES) {
        return Err("project metadata exceeds the supported size limit".into());
    }
    let primary_error = match read_manifest_candidate(&manifest, legacy_project_id) {
        Ok(project) => return Ok(project),
        Err(error) => error,
    };
    let mut failures = Vec::new();
    for candidate in recovery_candidates(project_root) {
        match read_manifest_candidate(&candidate, legacy_project_id) {
            Ok(project) => {
                publish_recovered_manifest(project_root, &project)?;
                eprintln!("recovered editor project from {}", candidate.display());
                return Ok(project);
            }
            Err(error) => failures.push(error),
        }
    }
    Err(if failures.is_empty() {
        format!("{primary_error}; no valid recovery copy is available")
    } else {
        format!("project recovery failed: {}", failures.join("; "))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_documents_above_old_limits_load_without_rewriting() {
        let root = std::env::temp_dir().join(format!("kelios-recovery-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("project.json");
        let project = ProjectManifest::new("long-recording", 65.0 * 60.0, 60);
        let mut bytes = serde_json::to_vec_pretty(&project).unwrap();
        bytes.resize(17 * 1024 * 1024, b' ');
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(read_or_recover_manifest(&root, "legacy").unwrap(), project);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert!(!root.join(".kelios-recovery-notice").exists());
        std::fs::File::create(&path).unwrap().set_len(MAX_EDITOR_MANIFEST_BYTES + 1).unwrap();
        assert!(read_manifest_candidate(&path, "legacy").unwrap_err().contains("too large"));
        std::fs::write(root.join("project.previous.json"), kelios_project::encode_manifest(&project).unwrap()).unwrap();
        assert!(read_or_recover_manifest(&root, "legacy").unwrap_err().contains("size limit"));
        assert_eq!(path.metadata().unwrap().len(), MAX_EDITOR_MANIFEST_BYTES + 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "requires an explicitly selected existing project; read-only"]
    fn verifies_user_selected_manifest_read_only() {
        let path = std::path::PathBuf::from(std::env::var_os("KELIOS_TEST_EXISTING_MANIFEST").expect("select a manifest"));
        let before = editor_read_bounded(&path, MAX_EDITOR_MANIFEST_BYTES).unwrap();
        let project = read_manifest_candidate(&path, "legacy").unwrap();
        let compact = kelios_project::encode_manifest(&project).unwrap();
        assert_eq!(decode_manifest(&compact, "legacy").unwrap(), project);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        println!("Read-only validation: {:.1} seconds, {} tracks, {} events, {} original bytes, {} compact bytes",
            project.duration_seconds(), project.tracks.len(), project.interactions.len(), before.len(), compact.len());
    }

    #[test]
    fn restores_the_newest_valid_backup_and_leaves_a_notice() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-recovery-test-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("project.json"), b"not valid json").unwrap();
        let project = ProjectManifest::new("recovered-project", 2.0, 30);
        std::fs::write(
            root.join("project.previous.json"),
            serde_json::to_vec_pretty(&project).unwrap(),
        )
        .unwrap();

        let recovered = read_or_recover_manifest(&root, "legacy").unwrap();

        assert_eq!(recovered.project_id, "recovered-project");
        assert!(read_manifest_candidate(&root.join("project.json"), "legacy").is_ok());
        assert!(take_project_recovery_notice(&root).is_some());
        assert!(take_project_recovery_notice(&root).is_none());
        assert!(std::fs::read_dir(&root).unwrap().flatten().any(|entry| entry
            .file_name()
            .to_string_lossy()
            .starts_with("project.corrupt.")));
        std::fs::remove_dir_all(root).unwrap();
    }
}
