use super::*;

pub(super) fn source_fingerprint(path: &std::path::Path) -> Result<(u64, u128), String> {
    let metadata = path
        .metadata()
        .map_err(|error| format!("could not inspect recording: {error}"))?;
    if !metadata.is_file() {
        return Err(String::from("selected recording is not a file"));
    }
    let modified_ms = metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    Ok((metadata.len(), modified_ms))
}

pub(super) fn combined_cache_path(
    app: &tauri::AppHandle,
    source: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    // Stable FNV-1a avoids leaking the source filename into application data
    // and does not depend on Rust's deliberately unspecified default hasher.
    let identity = if cfg!(windows) {
        source.to_string_lossy().to_lowercase()
    } else {
        source.to_string_lossy().into_owned()
    };
    let hash = identity
        .as_bytes()
        .iter()
        .fold(0xcbf29ce484222325u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
        });
    let cache_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("could not locate Kelios application data: {error}"))?
        .join("editor-projects");
    Ok(cache_dir.join(format!("{hash:016x}.json")))
}

pub(super) fn editor_thumbnail_cache_path(
    app: &tauri::AppHandle,
    source: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    let canonical_source = source
        .canonicalize()
        .map_err(|error| format!("could not resolve thumbnail source: {error}"))?;
    Ok(combined_cache_path(app, &canonical_source)?.with_extension("jpg"))
}

pub(super) fn write_combined_project_cache(
    app: &tauri::AppHandle,
    source: &std::path::Path,
    project: &ProjectManifest,
) -> Result<(), String> {
    let canonical_source = source
        .canonicalize()
        .map_err(|error| format!("could not resolve recording path: {error}"))?;
    let (source_len, source_modified_ms) = source_fingerprint(&canonical_source)?;
    project
        .validate()
        .map_err(|error| format!("combined editor project is invalid: {error}"))?;
    let cache_path = combined_cache_path(app, &canonical_source)?;
    let cache_dir = cache_path
        .parent()
        .ok_or_else(|| String::from("editor cache directory is invalid"))?;
    std::fs::create_dir_all(cache_dir)
        .map_err(|error| format!("could not create editor cache: {error}"))?;
    let payload = CombinedProjectCache {
        source_path: canonical_source.to_string_lossy().into_owned(),
        source_len,
        source_modified_ms,
        project: project.clone(),
    };
    let bytes =
        kelios_project::serialize_bounded_json(&payload, kelios_project::MAX_PROJECT_CACHE_BYTES)
            .map_err(|error| format!("could not encode editor cache: {error}"))?;
    if bytes.len() as u64 > MAX_EDITOR_DOCUMENT_BYTES {
        return Err("project exceeds the supported cache size".into());
    }
    let temporary = cache_path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = std::fs::File::create(&temporary)
        .map_err(|error| format!("could not create editor cache: {error}"))?;
    std::io::Write::write_all(&mut file, &bytes)
        .map_err(|error| format!("could not write editor cache: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("could not flush editor cache: {error}"))?;
    drop(file);
    if !cache_path.exists() {
        return std::fs::rename(&temporary, &cache_path)
            .map_err(|error| format!("could not publish editor cache: {error}"));
    }
    let previous = cache_path.with_extension("previous.json");
    let _ = std::fs::remove_file(&previous);
    std::fs::rename(&cache_path, &previous)
        .map_err(|error| format!("could not back up editor cache: {error}"))?;
    if let Err(error) = std::fs::rename(&temporary, &cache_path) {
        let _ = std::fs::rename(&previous, &cache_path);
        return Err(format!("could not publish editor cache: {error}"));
    }
    Ok(())
}

pub(super) fn read_valid_combined_cache(
    app: &tauri::AppHandle,
    canonical_source: &std::path::Path,
) -> Option<ProjectManifest> {
    const MAX_CACHE_BYTES: u64 = MAX_EDITOR_DOCUMENT_BYTES;
    let (source_len, source_modified_ms) = source_fingerprint(canonical_source).ok()?;
    let cache_path = combined_cache_path(app, canonical_source).ok()?;
    let previous = cache_path.with_extension("previous.json");
    let source_filename = canonical_source.file_name()?.to_str()?;
    for candidate in [&cache_path, &previous] {
        let Ok(metadata) = candidate.metadata() else {
            continue;
        };
        if !metadata.is_file() || metadata.len() > MAX_CACHE_BYTES {
            continue;
        }
        let Ok(bytes) = editor_read_bounded(&candidate, MAX_CACHE_BYTES) else {
            continue;
        };
        let Ok(mut cache) = serde_json::from_slice::<CombinedProjectCache>(&bytes) else {
            continue;
        };
        let Ok(project) = upgrade_combined_cache_project(&cache.project) else {
            continue;
        };
        cache.project = project;
        let valid = cache.source_path == canonical_source.to_string_lossy()
            && cache.source_len == source_len
            && cache.source_modified_ms == source_modified_ms
            && cache.project.assets.iter().any(|asset| {
                asset.kind == AssetKind::Video && asset.relative_path == source_filename
            })
            && cache.project.validate().is_ok();
        if valid {
            return Some(cache.project);
        }
    }
    None
}

pub(super) fn upgrade_combined_cache_project(
    project: &ProjectManifest,
) -> Result<ProjectManifest, String> {
    let bytes = serde_json::to_vec(project).map_err(|error| error.to_string())?;
    kelios_project::decode_manifest(&bytes, &project.project_id).map_err(|error| error.to_string())
}
