use super::*;

fn project_thumbnail_source(project_root:&Path,project:&ProjectManifest)->Option<(AssetKind,std::path::PathBuf)> {
    let mut clips=project.tracks.iter().filter(|track|track.kind==TrackKind::Screen)
        .flat_map(|track|&track.clips).collect::<Vec<_>>();
    clips.sort_by_key(|clip|clip.timeline_start_ticks);
    let timeline=clips.into_iter().filter_map(|clip|project.assets.iter().find(|asset|asset.id==clip.asset_id));
    timeline.chain(project.assets.iter().filter(|asset|!asset.is_element&&!asset.generated))
        .filter(|asset|matches!(asset.kind,AssetKind::Video|AssetKind::Image))
        .find_map(|asset|{
            let path=project_root.join(&asset.relative_path).canonicalize().ok()?;
            (path.starts_with(project_root)&&path.is_file()).then_some((asset.kind,path))
        })
}

#[cfg(test)]
mod thumbnail_tests {
    use super::*;
    #[test]
    fn project_cover_uses_timeline_images_and_rejects_outside_paths() {
        let folder=tempfile::tempdir().unwrap();let root=folder.path().canonicalize().unwrap();
        let mut project=ProjectManifest::new("image-cover",4.0,30);
        project.add_recording_track(TrackKind::Screen,"unused.mp4");
        for id in ["cover","later"] {
            std::fs::write(root.join(format!("{id}.png")),b"image fixture").unwrap();
            project.assets.push(kelios_project::ProjectAsset {id:id.into(),kind:AssetKind::Image,display_name:None,
                is_element:false,generated:false,relative_path:format!("{id}.png"),duration_ticks:2_000_000,waveform:None});
        }
        std::fs::write(root.join("unused.mp4"),b"unused video fixture").unwrap();
        let mut later=project.tracks[0].clips[0].clone();later.id="later-clip".into();later.asset_id="later".into();later.timeline_start_ticks=2_000_000;
        project.tracks[0].clips[0].asset_id="cover".into();project.tracks[0].clips.push(later);
        assert_eq!(project_thumbnail_source(&root,&project),Some((AssetKind::Image,root.join("cover.png"))));
        project.tracks[0].clips[0].timeline_start_ticks=3_000_000;project.tracks[0].clips[1].timeline_start_ticks=0;
        assert_eq!(project_thumbnail_source(&root,&project).unwrap().1,root.join("later.png"));
        std::fs::remove_file(root.join("later.png")).unwrap();
        assert_eq!(project_thumbnail_source(&root,&project).unwrap().1,root.join("cover.png"));
        project.assets.retain(|asset|asset.id=="later");
        let outside=tempfile::NamedTempFile::new().unwrap();
        project.assets[0].relative_path=outside.path().to_string_lossy().into_owned();
        assert!(project_thumbnail_source(&root,&project).is_none());
        project.assets.clear();assert!(project_thumbnail_source(&root,&project).is_none());
    }
}

pub(super) fn list_editor_recordings_blocking(
    app: &tauri::AppHandle,
) -> OpResult<Vec<EditorRecordingEntry>> {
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
                .and_then(|_| read_editor_project(&path))
            {
                Ok(project) => project,
                Err(error) => {
                    eprintln!("could not list editor project {}: {error}", path.display());
                    recordings.push(unavailable_recording_entry(
                        &path,
                        "Project details could not be loaded. Try opening it again.",
                    ));
                    continue;
                }
            };
            let thumbnail_path = project_thumbnail_source(&project_root,&project)
                .and_then(|(kind,source)| {
                    if kind==AssetKind::Image {Some(source)} else {
                        editor_thumbnail_cache_path(app,&source).ok()
                            .and_then(|cache|cached_editor_thumbnail(&source,&cache))
                    }
                })
                .map(|path| path.to_string_lossy().into_owned());
            let mut size_bytes = 0u64;
            // Empty projects have no media timestamps; their saved manifest
            // must still put a newly created project at the top of the library.
            let mut modified_ms = project_root.join("project.json").metadata()
                .map(|metadata|metadata_modified_ms(&metadata)).unwrap_or_default();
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
                duration_s: Some(project.output_duration_seconds()),
                track_count: project.tracks.len(),
                size_bytes,
                modified_ms,
                load_error: None,
            });
            continue;
        }
        if path.is_dir()
            && is_standalone_kelios_recording(&path)
            && (path.join("screen.mp4").is_file() || path.join("screen.mkv").is_file())
        {
            recordings.push(unavailable_recording_entry(
                &path,
                "Interrupted recording — not finalized",
            ));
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
                .map(ProjectManifest::output_duration_seconds),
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
    // Cover images and cached video frames can live outside the static asset
    // scope. Grant only the validated files returned by this catalog.
    for recording in &mut recordings {
        if let Some(path)=recording.thumbnail_path.as_deref() {
            if let Err(error)=app.asset_protocol_scope().allow_file(path) {
                eprintln!("could not expose project thumbnail: {error}");
                recording.thumbnail_path=None;
            }
        }
    }
    OpResult::ok(recordings)
}
