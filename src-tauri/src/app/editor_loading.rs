fn make_editor_session(output_path: std::path::PathBuf, project: ProjectManifest) -> EditorSession {
    let asset_root = if output_path.is_dir() {
        output_path.as_path()
    } else {
        output_path.parent().unwrap_or(output_path.as_path())
    };
    let asset_paths = project
        .assets
        .iter()
        .enumerate()
        .map(|(index, asset)| {
            let path = asset_root.join(&asset.relative_path);
            let thumbnail_path = (asset.kind == AssetKind::Video)
                .then(|| {
                    let cache = if output_path.is_dir() {
                        asset_root
                            .join(".kelios-thumbnails")
                            .join(format!("asset-{index}.jpg"))
                    } else {
                        asset_root.join(".kelios-thumbnails").join(format!(
                            "{}.jpg",
                            output_path
                                .file_name()
                                .and_then(|name| name.to_str())
                                .unwrap_or("recording")
                        ))
                    };
                    cached_editor_thumbnail(&path, &cache)
                })
                .flatten()
                .map(|thumbnail| thumbnail.to_string_lossy().into_owned());
            EditorAssetPath {
                asset_id: asset.id.clone(),
                path: path.to_string_lossy().into_owned(),
                thumbnail_path,
            }
        })
        .collect();
    EditorSession {
        output_path: output_path.to_string_lossy().into_owned(),
        project,
        asset_paths,
    }
}

fn read_editor_project(
    project_dir: &std::path::Path,
) -> Result<(std::path::PathBuf, ProjectManifest), String> {
    const MAX_MANIFEST_BYTES: u64 = 8 * 1024 * 1024;

    let canonical_root = match project_dir.canonicalize() {
        Ok(path) if path.is_dir() => path,
        Ok(_) => return Err(String::from("editor project path is not a directory")),
        Err(err) => return Err(format!("could not open editor project: {err}")),
    };
    let manifest_path = canonical_root.join("project.json");
    let metadata = match manifest_path.metadata() {
        Ok(metadata) => metadata,
        Err(err) => return Err(format!("could not read project manifest: {err}")),
    };
    if !metadata.is_file() || metadata.len() > MAX_MANIFEST_BYTES {
        return Err(String::from("project manifest is missing or too large"));
    }
    let bytes = match std::fs::read(&manifest_path) {
        Ok(bytes) => bytes,
        Err(err) => return Err(format!("could not read project manifest: {err}")),
    };
    let legacy_project_id = canonical_root
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("kelios-project");
    let mut manifest = match decode_manifest(&bytes, legacy_project_id) {
        Ok(manifest) => manifest,
        Err(err) => return Err(format!("project manifest is invalid: {err}")),
    };
    for asset in &mut manifest.assets {
        let asset_path = canonical_root.join(&asset.relative_path);
        let canonical_asset = match asset_path.canonicalize() {
            Ok(path) if path.is_file() => path,
            Ok(_) => {
                return Err(format!(
                    "project asset is not a file: {}",
                    asset.relative_path
                ));
            }
            Err(err) => {
                return Err(format!(
                    "project asset is unavailable ({}): {err}",
                    asset.relative_path
                ));
            }
        };
        if !canonical_asset.starts_with(&canonical_root) {
            return Err(format!(
                "project asset is outside the project directory: {}",
                asset.relative_path
            ));
        }
        if asset.kind == AssetKind::Audio && asset.waveform.is_none() {
            if let Ok(file) = std::fs::File::open(&canonical_asset) {
                let mut reader = std::io::BufReader::new(file);
                if let Ok(waveform) =
                    summarize_float_wav(&mut reader, DEFAULT_WAVEFORM_POINTS_PER_SECOND)
                {
                    asset.waveform = Some(waveform);
                }
            }
        }
    }
    if let Err(error) = manifest.validate() {
        return Err(format!("project waveform data is invalid: {error}"));
    }
    Ok((canonical_root, manifest))
}

fn source_fingerprint(path: &std::path::Path) -> Result<(u64, u128), String> {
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

fn combined_cache_path(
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

fn write_combined_project_cache(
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
    let bytes = serde_json::to_vec_pretty(&payload)
        .map_err(|error| format!("could not encode editor cache: {error}"))?;
    let temporary = cache_path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = std::fs::File::create(&temporary)
        .map_err(|error| format!("could not create editor cache: {error}"))?;
    std::io::Write::write_all(&mut file, &bytes)
        .map_err(|error| format!("could not write editor cache: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("could not flush editor cache: {error}"))?;
    drop(file);
    match std::fs::rename(&temporary, &cache_path) {
        Ok(()) => Ok(()),
        Err(error)
            if cache_path.is_file()
                && matches!(
                    error.kind(),
                    std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::PermissionDenied
                ) =>
        {
            // Windows rename does not replace an existing file. This cache is
            // reproducible, so this never removes the user's recording.
            std::fs::remove_file(&cache_path)
                .map_err(|error| format!("could not replace editor cache: {error}"))?;
            std::fs::rename(&temporary, &cache_path)
                .map_err(|error| format!("could not publish editor cache: {error}"))
        }
        Err(error) => Err(format!("could not publish editor cache: {error}")),
    }
}

fn read_valid_combined_cache(
    app: &tauri::AppHandle,
    canonical_source: &std::path::Path,
) -> Option<ProjectManifest> {
    const MAX_CACHE_BYTES: u64 = 16 * 1024 * 1024;
    let (source_len, source_modified_ms) = source_fingerprint(canonical_source).ok()?;
    let cache_path = combined_cache_path(app, canonical_source).ok()?;
    let metadata = cache_path.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > MAX_CACHE_BYTES {
        return None;
    }
    let cache =
        serde_json::from_slice::<CombinedProjectCache>(&std::fs::read(cache_path).ok()?).ok()?;
    let source_filename = canonical_source.file_name()?.to_str()?;
    let assets_match_source = cache
        .project
        .assets
        .iter()
        .all(|asset| asset.relative_path == source_filename);
    (cache.source_path == canonical_source.to_string_lossy()
        && cache.source_len == source_len
        && cache.source_modified_ms == source_modified_ms
        && assets_match_source
        && cache.project.validate().is_ok())
    .then_some(cache.project)
}

fn read_combined_recording(
    app: &tauri::AppHandle,
    source: &std::path::Path,
) -> Result<(std::path::PathBuf, ProjectManifest), String> {
    let canonical_source = source
        .canonicalize()
        .map_err(|error| format!("could not open recording: {error}"))?;
    let extension = canonical_source
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default();
    if !matches!(extension.to_ascii_lowercase().as_str(), "mp4" | "mkv") {
        return Err(String::from(
            "Kelios editor supports MP4 and MKV recordings",
        ));
    }
    if let Some(project) = read_valid_combined_cache(app, &canonical_source) {
        return Ok((canonical_source, project));
    }

    let probe = kelios_encode::probe_media(&canonical_source)
        .map_err(|error| format!("could not inspect recording: {error:#}"))?;
    let project_id = canonical_source
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("kelios-recording");
    let relative_path = canonical_source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| String::from("recording filename is not valid Unicode"))?;
    let mut project = ProjectManifest::new(project_id, probe.duration_s, probe.fps);
    project.add_recording_track(TrackKind::Screen, relative_path);
    if probe.has_audio {
        let waveform = match kelios_encode::summarize_media_audio(&canonical_source) {
            Ok(waveform) => waveform,
            Err(error) => {
                eprintln!("could not analyze embedded recording audio: {error:#}");
                None
            }
        };
        project.add_embedded_audio_track(relative_path, waveform);
    }
    project
        .validate()
        .map_err(|error| format!("generated editor project is invalid: {error}"))?;
    write_combined_project_cache(app, &canonical_source, &project)?;
    Ok((canonical_source, project))
}

#[tauri::command]
async fn list_editor_recordings(app: tauri::AppHandle) -> OpResult<Vec<EditorRecordingEntry>> {
    match tauri::async_runtime::spawn_blocking(move || list_editor_recordings_blocking(&app)).await
    {
        Ok(result) => result,
        Err(error) => OpResult::err(format!("could not load editor recordings: {error}")),
    }
}

fn list_editor_recordings_blocking(app: &tauri::AppHandle) -> OpResult<Vec<EditorRecordingEntry>> {
    let recordings_dir = default_out_dir(&app);
    if !recordings_dir.exists() {
        return OpResult::ok(Vec::new());
    }
    let canonical_root = match recordings_dir.canonicalize() {
        Ok(root) => root,
        Err(error) => return OpResult::err(format!("could not open recordings folder: {error}")),
    };
    let entries = match std::fs::read_dir(&canonical_root) {
        Ok(entries) => entries,
        Err(error) => return OpResult::err(format!("could not list recordings: {error}")),
    };
    let mut recordings = Vec::new();
    for entry in entries.flatten() {
        let Ok(path) = entry.path().canonicalize() else {
            continue;
        };
        if !path.starts_with(&canonical_root) {
            continue;
        }
        if path.is_dir() && path.join("project.json").is_file() {
            let Ok((project_root, project)) = read_editor_project(&path) else {
                continue;
            };
            let video_path = project
                .assets
                .iter()
                .find(|asset| asset.kind == AssetKind::Video)
                .and_then(|asset| project_root.join(&asset.relative_path).canonicalize().ok())
                .filter(|asset_path| asset_path.starts_with(&project_root) && asset_path.is_file());
            let thumbnail_path = video_path
                .as_deref()
                .and_then(|source| {
                    cached_editor_thumbnail(source, &project_root.join(".kelios-thumbnail.jpg"))
                })
                .map(|path| path.to_string_lossy().into_owned());
            let mut size_bytes = 0u64;
            let mut modified_ms = 0u128;
            for asset in &project.assets {
                if let Ok(metadata) = project_root.join(&asset.relative_path).metadata() {
                    size_bytes = size_bytes.saturating_add(metadata.len());
                    modified_ms = modified_ms.max(metadata_modified_ms(&metadata));
                }
            }
            recordings.push(EditorRecordingEntry {
                path: project_root.to_string_lossy().into_owned(),
                name: project.project_id.clone(),
                thumbnail_path,
                duration_s: Some(project.duration_seconds()),
                track_count: project.tracks.len(),
                size_bytes,
                modified_ms,
            });
            continue;
        }
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !path.is_file() || !matches!(extension.as_str(), "mp4" | "mkv") {
            continue;
        }
        let Ok(metadata) = path.metadata() else {
            continue;
        };
        let cached_project = read_valid_combined_cache(&app, &path);
        let thumbnail_cache = canonical_root.join(".kelios-thumbnails").join(format!(
            "{}.jpg",
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("recording")
        ));
        recordings.push(EditorRecordingEntry {
            path: path.to_string_lossy().into_owned(),
            name: path
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or("Kelios recording")
                .to_owned(),
            thumbnail_path: cached_editor_thumbnail(&path, &thumbnail_cache)
                .map(|thumbnail| thumbnail.to_string_lossy().into_owned()),
            duration_s: cached_project
                .as_ref()
                .map(ProjectManifest::duration_seconds),
            track_count: cached_project
                .as_ref()
                .map(|project| project.tracks.len())
                .unwrap_or(1),
            size_bytes: metadata.len(),
            modified_ms: metadata_modified_ms(&metadata),
        });
    }
    recordings.sort_by(|left, right| {
        right
            .modified_ms
            .cmp(&left.modified_ms)
            .then_with(|| left.name.cmp(&right.name))
    });
    recordings.truncate(500);
    OpResult::ok(recordings)
}

fn cached_editor_thumbnail(
    source: &std::path::Path,
    thumbnail: &std::path::Path,
) -> Option<std::path::PathBuf> {
    let source_modified = source
        .metadata()
        .and_then(|metadata| metadata.modified())
        .ok();
    let cache_is_current = thumbnail
        .metadata()
        .ok()
        .filter(|metadata| metadata.len() > 0)
        .and_then(|metadata| metadata.modified().ok())
        .zip(source_modified)
        .map(|(thumbnail_modified, source_modified)| thumbnail_modified >= source_modified)
        .unwrap_or(false);
    if cache_is_current {
        return Some(thumbnail.to_path_buf());
    }
    if let Err(error) = kelios_encode::generate_media_thumbnail(source, thumbnail) {
        eprintln!("could not generate editor thumbnail: {error:#}");
        return None;
    }
    Some(thumbnail.to_path_buf())
}

fn metadata_modified_ms(metadata: &std::fs::Metadata) -> u128 {
    metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis())
        .unwrap_or(0)
}

#[tauri::command]
fn open_editor_recording(
    path: String,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<()> {
    let recordings_root = match default_out_dir(&app).canonicalize() {
        Ok(root) => root,
        Err(error) => return OpResult::err(format!("could not open recordings folder: {error}")),
    };
    let selected = match std::path::PathBuf::from(path).canonicalize() {
        Ok(path) if path.starts_with(&recordings_root) => path,
        Ok(_) => {
            return OpResult::err("selected recording is outside the Kelios recordings folder")
        }
        Err(error) => return OpResult::err(format!("recording is unavailable: {error}")),
    };
    let loaded = if selected.is_dir() {
        read_editor_project(&selected).map(|(root, project)| (root, project))
    } else if selected
        .parent()
        .map(|parent| parent.join("project.json").is_file())
        .unwrap_or(false)
    {
        read_editor_project(selected.parent().unwrap()).map(|(root, project)| (root, project))
    } else {
        read_combined_recording(&app, &selected)
    };
    let (output_path, project) = match loaded {
        Ok(project) => project,
        Err(error) => return OpResult::err(error),
    };
    let editor_session = make_editor_session(output_path, project);
    state.12.lock().unwrap().reset(&editor_session.output_path);
    *state.10.lock().unwrap() = Some(editor_session);
    match configure_main_workspace(&app, true) {
        Ok(()) => OpResult::ok(()),
        Err(error) => OpResult::err(error),
    }
}
