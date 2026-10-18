use super::*;
#[path = "canvas_pattern.rs"]
mod canvas_pattern;

pub(super) fn import_editor_assets_blocking(
    app: &tauri::AppHandle,
    output_path: &std::path::Path,
    project: &ProjectManifest,
    requested_kind: &str,
    files: &[std::path::PathBuf],
) -> Result<ProjectManifest, String> {
    protect_active_recording_path(output_path)?;
    for source in files {
        protect_active_recording_path(source)?;
    }
    if requested_kind == "canvas_pattern" {
        let (edited, mut staged) = canvas_pattern::stage_pattern(output_path, project, files)?;
        persist_editor_project(app, output_path, &edited)?;
        staged.keep = true;
        return Ok(edited);
    }
    if requested_kind == "recording_track" {
        if files.len() != 1 {
            return Err("Choose one Kelios recording folder.".into());
        }
        let (edited, mut staged) = stage_kelios_recording_import(output_path, project, &files[0])?;
        persist_editor_project(app, output_path, &edited)?;
        staged.keep = true;
        return Ok(edited);
    }
    let asset_root = editor_asset_root(output_path);
    let import_dir = editor_import_directory(output_path);
    std::fs::create_dir_all(&import_dir)
        .map_err(|error| format!("could not create the project media folder: {error}"))?;
    let canonical_root = asset_root
        .canonicalize()
        .map_err(|error| format!("could not resolve the project folder: {error}"))?;
    let mut edited = project.clone();
    let mut copied = Vec::new();
    let mut imported_asset_ids = Vec::new();
    for (sequence, source) in files.iter().enumerate() {
        let metadata = source
            .metadata()
            .map_err(|error| format!("could not inspect {}: {error}", source.display()))?;
        if !metadata.is_file() || metadata.len() > 20 * 1024 * 1024 * 1024 {
            return Err(format!("{} is not a supported file", source.display()));
        }
        let extension = source
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let kind = if matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp") {
            AssetKind::Image
        } else if matches!(
            extension.as_str(),
            "wav" | "mp3" | "m4a" | "aac" | "flac" | "ogg" | "opus"
        ) {
            AssetKind::Audio
        } else {
            AssetKind::Video
        };
        if requested_kind == "elements" && kind != AssetKind::Image {
            return Err(format!("{} is not a supported image", source.display()));
        }
        if requested_kind != "elements" && (requested_kind == "audio") != (kind == AssetKind::Audio)
        {
            return Err(format!(
                "{} does not match the selected library",
                source.display()
            ));
        }
        let probe = if kind == AssetKind::Image {
            None
        } else {
            Some(
                kelios_encode::probe_media(source)
                    .map_err(|error| format!("could not read {}: {error:#}", source.display()))?,
            )
        };
        if kind == AssetKind::Video
            && probe.is_none_or(|value| value.width.is_none() || value.height.is_none())
        {
            return Err(format!(
                "{} does not contain a video stream",
                source.display()
            ));
        }
        if kind == AssetKind::Audio && probe.is_none_or(|value| !value.has_audio) {
            return Err(format!(
                "{} does not contain an audio stream",
                source.display()
            ));
        }
        let display_name = source
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("Imported media")
            .to_owned();
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let filename = format!("{nonce}-{sequence}-{}", safe_import_filename(&display_name));
        let destination = import_dir.join(filename);
        std::fs::copy(source, &destination)
            .map_err(|error| format!("could not copy {display_name}: {error}"))?;
        copied.push(destination.clone());
        let canonical_destination = destination
            .canonicalize()
            .map_err(|error| format!("could not verify imported media: {error}"))?;
        if !canonical_destination.starts_with(&canonical_root) {
            return Err(String::from("imported media escaped the project folder"));
        }
        let relative_path = canonical_destination
            .strip_prefix(&canonical_root)
            .map_err(|_| String::from("could not create a portable media path"))?
            .to_string_lossy()
            .replace('\\', "/");
        let duration_ticks = if kind == AssetKind::Image {
            u64::from(project.timebase.ticks_per_second) * 5
        } else {
            kelios_project::seconds_to_ticks(probe.unwrap().duration_s)
        };
        if duration_ticks == 0 {
            return Err(format!("{display_name} has no usable duration"));
        }
        let id = format!("asset-import-{nonce}-{sequence}");
        let waveform = if kind == AssetKind::Audio {
            kelios_encode::summarize_media_audio(&canonical_destination).unwrap_or(None)
        } else {
            None
        };
        edited.assets.push(ProjectAsset {
            id: id.clone(),
            kind,
            display_name: Some(display_name),
            is_element: requested_kind == "elements",
            generated: false,
            relative_path,
            duration_ticks,
            waveform,
        });
        if kind == AssetKind::Video && probe.is_some_and(|probe| probe.has_audio) {
            edited.register_imported_video_audio(
                &id,
                kelios_encode::summarize_media_audio(&canonical_destination).unwrap_or(None),
            );
        }
        imported_asset_ids.push(id);
    }
    if requested_kind == "video_track" {
        for asset_id in imported_asset_ids {
            if let Err(error) =
                edited.apply_edit(EditOperation::AppendAssetToVideoTrack { asset_id })
            {
                for path in &copied {
                    let _ = std::fs::remove_file(path);
                }
                return Err(error.to_string());
            }
        }
    }
    edited
        .validate()
        .map_err(|error| format!("imported media is invalid: {error}"))?;
    if let Err(error) = persist_editor_project(app, output_path, &edited) {
        for path in copied {
            let _ = std::fs::remove_file(path);
        }
        return Err(error);
    }
    Ok(edited)
}
