fn make_editor_session(
    app: &tauri::AppHandle,
    output_path: std::path::PathBuf,
    mut project: ProjectManifest,
) -> EditorSession {
    let asset_root = if output_path.is_dir() {
        output_path.as_path()
    } else {
        output_path.parent().unwrap_or(output_path.as_path())
    };
    // Backfill companion audio metadata for imports saved by earlier builds.
    // No source rewriting or extra audio timeline is needed.
    let imported_videos: Vec<_> = project.assets.iter().filter(|asset| asset.kind == AssetKind::Video
        && asset.display_name.is_some() && !asset.is_element
        && project.imported_video_audio_asset(&asset.id).is_none()).cloned().collect();
    for asset in imported_videos {
        let path = asset_root.join(&asset.relative_path);
        if kelios_encode::probe_media(&path).is_ok_and(|probe| probe.has_audio) {
            project.register_imported_video_audio(&asset.id, kelios_encode::summarize_media_audio(&path).unwrap_or(None));
        }
    }
    let asset_paths: Vec<EditorAssetPath> = project
        .assets
        .iter()
        .enumerate()
        .map(|(index, asset)| {
            let path = asset_root.join(&asset.relative_path);
            let thumbnail_path = match asset.kind {
                AssetKind::Image => Some(path.to_string_lossy().into_owned()),
                AssetKind::Video => {
                    let cache = if output_path.is_dir() {
                        Some(asset_root
                            .join(".kelios-thumbnails")
                            .join(format!("asset-{index}-{}.jpg", asset.id)))
                    } else {
                        editor_thumbnail_cache_path(app, &path).ok()
                    };
                    cache.as_deref().and_then(|cache| cached_editor_thumbnail(&path, cache))
                        .map(|thumbnail| thumbnail.to_string_lossy().into_owned())
                }
                _ => None,
            };
            EditorAssetPath {
                asset_id: asset.id.clone(),
                path: path.to_string_lossy().into_owned(),
                thumbnail_path,
            }
        })
        .collect();
    let source_aspect_ratio = project.recording_source_asset_id.as_ref()
        .and_then(|id| asset_paths.iter().find(|asset| &asset.asset_id == id))
        .or_else(|| project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Screen)
        .and_then(|track| track.clips.first())
        .and_then(|clip| asset_paths.iter().find(|asset| asset.asset_id == clip.asset_id)))
        .and_then(|asset| kelios_encode::probe_media(std::path::Path::new(&asset.path)).ok())
        .and_then(|probe| match (probe.width, probe.height) {
            (Some(width), Some(height)) if height > 0 => Some(f64::from(width) / f64::from(height)),
            _ => None,
        });
    let recovery_notice = output_path
        .is_dir()
        .then(|| take_project_recovery_notice(&output_path))
        .flatten();
    EditorSession {
        edit_revision: EditorRevision::fresh(),
        manifest_fingerprint: editor_manifest_fingerprint(app, &output_path).ok().flatten(),
        output_path: output_path.to_string_lossy().into_owned(),
        project,
        asset_paths,
        source_aspect_ratio,
        recovery_notice,
    }
}

fn read_editor_project(
    project_dir: &std::path::Path,
) -> Result<(std::path::PathBuf, ProjectManifest), String> {
    let canonical_root = match project_dir.canonicalize() {
        Ok(path) if path.is_dir() => path,
        Ok(_) => return Err(String::from("editor project path is not a directory")),
        Err(err) => return Err(format!("could not open editor project: {err}")),
    };
    let legacy_project_id = canonical_root
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("kelios-project");
    let mut manifest = read_or_recover_manifest(&canonical_root, legacy_project_id)?;
    let mut repaired_asset_paths = false;
    for asset in &mut manifest.assets {
        let mut asset_path = canonical_root.join(&asset.relative_path);
        if !asset_path.is_file() {
            if let Some(project_name) = canonical_root.file_name() {
                let relative = std::path::Path::new(&asset.relative_path);
                let mut components = relative.components();
                if components
                    .next()
                    .is_some_and(|component| component.as_os_str() == project_name)
                {
                    let corrected = components.as_path();
                    let corrected_path = canonical_root.join(corrected);
                    if corrected_path.is_file() {
                        asset.relative_path = corrected.to_string_lossy().replace('\\', "/");
                        asset_path = corrected_path;
                        repaired_asset_paths = true;
                    }
                }
            }
        }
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
        if asset.generated && !manifest.element_designs.contains_key(&asset.id)
            && canonical_asset.extension().and_then(|extension| extension.to_str()) == Some("png") {
            if let Some(kind) = asset.display_name.as_deref().map(str::to_ascii_lowercase) {
                if let Some((_, svg)) = editor_element_definition(&kind) {
                    kelios_encode::render_svg_asset(svg.as_bytes(), &canonical_asset).map_err(
                        |error| format!("could not refresh generated element: {error:#}"),
                    )?;
                }
            }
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
    if repaired_asset_paths {
        write_editor_project_manifest(&canonical_root, &manifest)
            .map_err(|error| format!("could not repair project asset paths: {error}"))?;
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

fn editor_thumbnail_cache_path(
    app: &tauri::AppHandle,
    source: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    let canonical_source = source
        .canonicalize()
        .map_err(|error| format!("could not resolve thumbnail source: {error}"))?;
    Ok(combined_cache_path(app, &canonical_source)?.with_extension("jpg"))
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
    let bytes = kelios_project::serialize_bounded_json(&payload, kelios_project::MAX_PROJECT_CACHE_BYTES)
        .map_err(|error| format!("could not encode editor cache: {error}"))?;
    if bytes.len() as u64 > MAX_EDITOR_DOCUMENT_BYTES { return Err("project exceeds the supported cache size".into()); }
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

fn read_valid_combined_cache(
    app: &tauri::AppHandle,
    canonical_source: &std::path::Path,
) -> Option<ProjectManifest> {
    const MAX_CACHE_BYTES: u64 = MAX_EDITOR_DOCUMENT_BYTES;
    let (source_len, source_modified_ms) = source_fingerprint(canonical_source).ok()?;
    let cache_path = combined_cache_path(app, canonical_source).ok()?;
    let previous = cache_path.with_extension("previous.json");
    let source_filename = canonical_source.file_name()?.to_str()?;
    for candidate in [&cache_path, &previous] {
        let Ok(metadata) = candidate.metadata() else { continue };
        if !metadata.is_file() || metadata.len() > MAX_CACHE_BYTES { continue; }
        let Ok(bytes) = editor_read_bounded(&candidate, MAX_CACHE_BYTES) else { continue };
        let Ok(mut cache) = serde_json::from_slice::<CombinedProjectCache>(&bytes) else { continue };
        let Ok(project) = upgrade_combined_cache_project(&cache.project) else { continue };
        cache.project = project;
        let valid = cache.source_path == canonical_source.to_string_lossy()
            && cache.source_len == source_len
            && cache.source_modified_ms == source_modified_ms
            && cache.project.assets.iter().any(|asset| {
                asset.kind == AssetKind::Video && asset.relative_path == source_filename
            })
            && cache.project.validate().is_ok();
        if valid { return Some(cache.project); }
    }
    None
}

fn upgrade_combined_cache_project(project: &ProjectManifest) -> Result<ProjectManifest, String> {
    let bytes = serde_json::to_vec(project).map_err(|error| error.to_string())?;
    kelios_project::decode_manifest(&bytes, &project.project_id).map_err(|error| error.to_string())
}

#[cfg(test)]
mod combined_cache_migration_tests {
    use super::*;

    #[test]
    fn upgrading_a_combined_cache_keeps_cuts_speed_and_visual_edits() {
        let mut project = ProjectManifest::new("cached-edit", 4.0, 30);
        project.add_recording_track(TrackKind::Screen, "recording.mp4");
        project.apply_edit(EditOperation::Split { clip_id: "clip-screen".into(), timeline_ticks: 2_000_000 }).unwrap();
        project.apply_edit(EditOperation::SetTrackSpeed { track_id: "track-screen".into(), speed_milli: 2000 }).unwrap();
        project.tracks[0].clips[0].visual.crop_left = 1000;
        project.schema_version = 13;
        let upgraded = upgrade_combined_cache_project(&project).unwrap();
        assert_eq!(upgraded.schema_version, kelios_project::CURRENT_SCHEMA_VERSION);
        assert_eq!(upgraded.tracks, project.tracks);
        assert_eq!(upgraded.duration_ticks, project.duration_ticks);
        assert_eq!(project.schema_version, 13, "Migration must not modify the original object/file");
    }
}

fn read_combined_recording(
    app: &tauri::AppHandle,
    source: &std::path::Path,
) -> Result<(std::path::PathBuf, ProjectManifest), String> {
    recover_editor_transactions(app, source)?;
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
    // Listing may repair/recover manifests, so it shares the mutation boundary.
    let state: State<AppState> = app.state();
    let _mutation = state.20.lock().unwrap();
    let recordings_dir = default_out_dir(app);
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
        if protect_active_recording_path(&path).is_err() {
            recordings.push(unavailable_recording_entry(&path, "Recording in progress"));
            continue;
        }
        if path.is_dir() && path.join("project.json").is_file() {
            let (project_root, project) = match recover_editor_transactions(app, &path)
                .and_then(|_| read_editor_project(&path)) {
                Ok(project) => project,
                Err(error) => {
                    eprintln!("could not list editor project {}: {error}", path.display());
                    recordings.push(unavailable_recording_entry(&path, "Project details could not be loaded. Try opening it again."));
                    continue;
                }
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
                load_error: None,
            });
            continue;
        }
        if path.is_dir() && is_standalone_kelios_recording(&path)
            && (path.join("screen.mp4").is_file() || path.join("screen.mkv").is_file()) {
            recordings.push(unavailable_recording_entry(&path, "Interrupted recording — not finalized"));
            continue;
        }
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !path.is_file()
            || !matches!(extension.as_str(), "mp4" | "mkv")
            || !is_standalone_kelios_recording(&path)
        {
            continue;
        }
        let Ok(metadata) = path.metadata() else {
            continue;
        };
        let cached_project = read_valid_combined_cache(app, &path);
        let thumbnail_cache = editor_thumbnail_cache_path(app, &path).ok();
        recordings.push(EditorRecordingEntry {
            path: path.to_string_lossy().into_owned(),
            name: path
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or("Kelios recording")
                .to_owned(),
            thumbnail_path: thumbnail_cache
                .as_deref()
                .and_then(|cache| cached_editor_thumbnail(&path, cache))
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
            load_error: None,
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

fn unavailable_recording_entry(path: &std::path::Path, message: &str) -> EditorRecordingEntry {
    EditorRecordingEntry {
        path: path.to_string_lossy().into_owned(),
        name: path.file_name().and_then(|name| name.to_str()).unwrap_or("Kelios recording").to_owned(),
        thumbnail_path: None,
        duration_s: None,
        track_count: 0,
        size_bytes: 0,
        modified_ms: path.metadata().map(|metadata| metadata_modified_ms(&metadata)).unwrap_or_default(),
        load_error: Some(message.to_owned()),
    }
}

/// Combined recordings created by the recorder have a reserved timestamp stem.
/// Exported files may be saved beside them, but they are outputs, not projects.
fn is_standalone_kelios_recording(path: &std::path::Path) -> bool {
    let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
        return false;
    };
    let Some(timestamp) = stem.strip_prefix("kelios-") else {
        return false;
    };
    (13..=20).contains(&timestamp.len()) && timestamp.bytes().all(|byte| byte.is_ascii_digit())
}

/// Only recognize recorder-owned raw folders, never arbitrary directories.
/// Active-session and canonical-root protection must be checked by the caller.
fn is_interrupted_recording_directory(path: &std::path::Path) -> bool {
    if !path.is_dir() || path.extension().is_some() || !is_standalone_kelios_recording(path)
        || path.join("project.json").exists()
        || !(path.join("screen.mkv").is_file() || path.join("screen.mp4").is_file()) {
        return false;
    }
    let Ok(mut entries) = std::fs::read_dir(path) else { return false; };
    entries.all(|entry| {
        let Ok(entry) = entry else { return false; };
        let Ok(kind) = entry.file_type() else { return false; };
        kind.is_file() && matches!(entry.file_name().to_str(),
            Some("screen.mkv" | "screen.mp4" | "camera.mkv" | "camera.mp4"
                | "microphone.wav" | "system-audio.wav"))
    })
}

#[cfg(test)]
mod standalone_recording_tests {
    use super::is_standalone_kelios_recording;
    use std::path::Path;

    #[test]
    fn interrupted_folder_requires_recorder_media_and_rejects_unrelated_contents() {
        let root = std::env::temp_dir().join(format!("kelios-interrupted-test-{}", uuid::Uuid::new_v4()));
        let folder = root.join("kelios-1791905768364");
        std::fs::create_dir_all(&folder).unwrap();
        assert!(!super::is_interrupted_recording_directory(&folder));
        std::fs::write(folder.join("screen.mkv"), []).unwrap();
        std::fs::write(folder.join("microphone.wav"), []).unwrap();
        assert!(super::is_interrupted_recording_directory(&folder));
        std::fs::write(folder.join("project.json"), []).unwrap();
        assert!(!super::is_interrupted_recording_directory(&folder));
        std::fs::remove_file(folder.join("project.json")).unwrap();
        std::fs::write(folder.join("unrelated.txt"), []).unwrap();
        assert!(!super::is_interrupted_recording_directory(&folder));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn unavailable_recording_remains_a_serializable_library_entry() {
        let entry = super::unavailable_recording_entry(Path::new("kelios-1790761224562"), "Project details unavailable");
        let value = serde_json::to_value(&entry).unwrap();
        assert_eq!(value["name"], "kelios-1790761224562");
        assert_eq!(value["load_error"], "Project details unavailable");
        assert!(value["duration_s"].is_null());
    }

    #[test]
    fn exported_files_are_not_projects() {
        assert!(is_standalone_kelios_recording(Path::new("kelios-1790761224562.mp4")));
        assert!(!is_standalone_kelios_recording(Path::new("kelios-1790761224562-edited.mp4")));
        assert!(!is_standalone_kelios_recording(Path::new("finished-video.mp4")));
    }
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
async fn open_editor_recording(path: String, app: tauri::AppHandle) -> OpResult<()> {
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        open_editor_recording_blocking(path, app.clone(), state)
    }).await {
        Ok(result) => result,
        Err(_) => OpResult::err("editor project could not be opened"),
    }
}

fn open_editor_recording_blocking(
    path: String,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<()> {
    invalidate_editor_proposals(&state);
    let _mutation = state.20.lock().unwrap();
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
    if let Err(error) = protect_active_recording_path(&selected) { return OpResult::err(error); }
    let loaded = if selected.is_dir() {
        recover_editor_transactions(&app, &selected).and_then(|_| read_editor_project(&selected))
    } else if selected
        .parent()
        .map(|parent| parent.join("project.json").is_file())
        .unwrap_or(false)
    {
        recover_editor_transactions(&app, selected.parent().unwrap()).and_then(|_| read_editor_project(selected.parent().unwrap()))
    } else {
        read_combined_recording(&app, &selected)
    };
    let (output_path, project) = match loaded {
        Ok(project) => project,
        Err(error) => return OpResult::err(error),
    };
    let editor_session = make_editor_session(&app, output_path, project);
    state.12.lock().unwrap().reset(&editor_session.output_path);
    *state.10.lock().unwrap() = Some(editor_session);
    OpResult::ok(())
}
