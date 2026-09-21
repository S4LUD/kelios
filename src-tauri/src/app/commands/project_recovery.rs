const MAX_EDITOR_MANIFEST_BYTES: u64 = 8 * 1024 * 1024;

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
    let bytes = std::fs::read(path)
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
    if manifest.exists() {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let corrupt = project_root.join(format!("project.corrupt.{timestamp}.json"));
        std::fs::rename(&manifest, corrupt)
            .map_err(|error| format!("could not preserve corrupt manifest: {error}"))?;
    }
    let temporary = project_root.join(format!("project.recovery.{}.tmp", std::process::id()));
    let bytes = serde_json::to_vec_pretty(project)
        .map_err(|error| format!("could not encode recovered project: {error}"))?;
    let mut file = std::fs::File::create(&temporary)
        .map_err(|error| format!("could not create recovered manifest: {error}"))?;
    std::io::Write::write_all(&mut file, &bytes)
        .map_err(|error| format!("could not write recovered manifest: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("could not flush recovered manifest: {error}"))?;
    drop(file);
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
    if let Ok(project) = read_manifest_candidate(&manifest, legacy_project_id) {
        return Ok(project);
    }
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
        String::from("project manifest is missing or invalid and no recovery copy is available")
    } else {
        format!("project recovery failed: {}", failures.join("; "))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
