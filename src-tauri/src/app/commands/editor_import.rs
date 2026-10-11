#[tauri::command]
async fn import_editor_assets(
    kind: String,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<OpResult<EditorEditResult>, String> {
    let expected = match kind.as_str() {
        "media" => "media",
        "video_track" => "media",
        "audio" => "audio",
        "elements" => "elements",
        _ => return Ok(OpResult::err("unsupported import type")),
    };
    let current = {
        let _mutation = state.20.lock().unwrap();
        match state.10.lock().unwrap().clone() {
            Some(session) => session,
            None => return Ok(OpResult::err("no editor project is open")),
        }
    };
    let files = tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new();
        dialog = if expected == "media" {
            dialog.add_filter(
                "Video and images",
                &["mp4", "mkv", "mov", "webm", "avi", "png", "jpg", "jpeg", "webp", "bmp"],
            )
        } else if expected == "audio" {
            dialog.add_filter(
                "Audio",
                &["wav", "mp3", "m4a", "aac", "flac", "ogg", "opus"],
            )
        } else {
            dialog.add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp"])
        };
        dialog.pick_files()
    })
    .await
    .map_err(|error| format!("could not open import dialog: {error}"))?;
    let Some(files) = files else {
        return Ok(OpResult::err("media import was canceled"));
    };
    if files.is_empty() || files.len() > 100 {
        return Ok(OpResult::err("select between 1 and 100 files"));
    }

    let import_kind = kind.clone();
    let import_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = import_app.state();
        let _mutation = state.20.lock().unwrap();
        let active = state.10.lock().unwrap().clone().ok_or("no editor project is open")?;
        current.edit_revision.require_current(&active.edit_revision)?;
        let revision = active.edit_revision.next()?;
        let output_path = std::path::PathBuf::from(&active.output_path);
        let edited = import_editor_assets_blocking(&import_app, &output_path, &active.project, &import_kind, &files)?;
        let mut history = state.12.lock().unwrap();
        history.ensure_project(&active.output_path);
        history.push_undo(EditorHistoryEntry {
            project: active.project,
            label: match import_kind.as_str() {
                "audio" => "Imported audio", "elements" => "Imported element",
                "video_track" => "Added media to video track", _ => "Imported media",
            }.into(),
        });
        history.redo.clear();
        *state.10.lock().unwrap() = Some(make_revised_editor_session(&import_app, output_path, edited.clone(), revision));
        Ok::<_, String>(EditorEditResult { project: edited, can_undo: true, can_redo: false })
    })
    .await
    .map_err(|error| format!("media import task failed: {error}"))?;
    Ok(match result { Ok(value) => OpResult::ok(value), Err(error) => OpResult::err(error) })
}

fn import_editor_assets_blocking(
    app: &tauri::AppHandle,
    output_path: &std::path::Path,
    project: &ProjectManifest,
    requested_kind: &str,
    files: &[std::path::PathBuf],
) -> Result<ProjectManifest, String> {
    protect_active_recording_path(output_path)?;
    for source in files { protect_active_recording_path(source)?; }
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
        let metadata = source.metadata().map_err(|error| format!("could not inspect {}: {error}", source.display()))?;
        if !metadata.is_file() || metadata.len() > 20 * 1024 * 1024 * 1024 {
            return Err(format!("{} is not a supported file", source.display()));
        }
        let extension = source.extension().and_then(|value| value.to_str()).unwrap_or_default().to_ascii_lowercase();
        let kind = if matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp") {
            AssetKind::Image
        } else if matches!(extension.as_str(), "wav" | "mp3" | "m4a" | "aac" | "flac" | "ogg" | "opus") {
            AssetKind::Audio
        } else {
            AssetKind::Video
        };
        if requested_kind == "elements" && kind != AssetKind::Image {
            return Err(format!("{} is not a supported image", source.display()));
        }
        if requested_kind != "elements"
            && (requested_kind == "audio") != (kind == AssetKind::Audio)
        {
            return Err(format!("{} does not match the selected library", source.display()));
        }
        let probe = if kind == AssetKind::Image {
            None
        } else {
            Some(kelios_encode::probe_media(source).map_err(|error| format!("could not read {}: {error:#}", source.display()))?)
        };
        if kind == AssetKind::Video && probe.is_none_or(|value| value.width.is_none() || value.height.is_none()) {
            return Err(format!("{} does not contain a video stream", source.display()));
        }
        if kind == AssetKind::Audio && probe.is_none_or(|value| !value.has_audio) {
            return Err(format!("{} does not contain an audio stream", source.display()));
        }
        let display_name = source.file_name().and_then(|value| value.to_str()).unwrap_or("Imported media").to_owned();
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let filename = format!("{nonce}-{sequence}-{}", safe_import_filename(&display_name));
        let destination = import_dir.join(filename);
        std::fs::copy(source, &destination).map_err(|error| format!("could not copy {display_name}: {error}"))?;
        copied.push(destination.clone());
        let canonical_destination = destination.canonicalize().map_err(|error| format!("could not verify imported media: {error}"))?;
        if !canonical_destination.starts_with(&canonical_root) {
            return Err(String::from("imported media escaped the project folder"));
        }
        let relative_path = canonical_destination.strip_prefix(&canonical_root).map_err(|_| String::from("could not create a portable media path"))?.to_string_lossy().replace('\\', "/");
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
            edited.register_imported_video_audio(&id,
                kelios_encode::summarize_media_audio(&canonical_destination).unwrap_or(None));
        }
        imported_asset_ids.push(id);
    }
    if requested_kind == "video_track" {
        for asset_id in imported_asset_ids {
            if let Err(error) = edited.apply_edit(EditOperation::AppendAssetToVideoTrack { asset_id }) {
                for path in &copied {
                    let _ = std::fs::remove_file(path);
                }
                return Err(error.to_string());
            }
        }
    }
    edited.validate().map_err(|error| format!("imported media is invalid: {error}"))?;
    if let Err(error) = persist_editor_project(app, output_path, &edited) {
        for path in copied {
            let _ = std::fs::remove_file(path);
        }
        return Err(error);
    }
    Ok(edited)
}

fn editor_import_directory(output_path: &std::path::Path) -> std::path::PathBuf {
    if output_path.is_dir() {
        output_path.join("assets").join("imports")
    } else {
        let asset_root = output_path.parent().unwrap_or(output_path);
        let stem = output_path
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("recording");
        asset_root
            .join(".kelios-imports")
            .join(safe_import_filename(stem))
    }
}

fn editor_asset_root(output_path: &std::path::Path) -> &std::path::Path {
    if output_path.is_dir() {
        output_path
    } else {
        output_path.parent().unwrap_or(output_path)
    }
}

fn editor_element_definition(kind: &str) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        "rectangle" => ("Rectangle", r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="360" viewBox="0 0 640 360"><rect x="12" y="12" width="616" height="336" rx="36" fill="#8eabff"/></svg>"##),
        "circle" => ("Circle", r##"<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512"><circle cx="256" cy="256" r="238" fill="#8eabff"/></svg>"##),
        "arrow" => ("Arrow", r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="320" viewBox="0 0 640 320"><path d="M24 112h376V36l216 124-216 124v-76H24z" fill="#8eabff"/></svg>"##),
        "star" => ("Star", r##"<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512"><path d="m256 22 67 151 165 17-123 111 35 163-144-83-144 83 35-163L24 190l165-17z" fill="#ffd972"/></svg>"##),
        "callout" => ("Callout", r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="420" viewBox="0 0 640 420"><path d="M28 28h584v292H250l-122 78 34-78H28z" fill="#ffffff"/></svg>"##),
        _ => return None,
    })
}

fn text_element_svg(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 80 || text.chars().any(char::is_control) {
        return Err(String::from("text must be between 1 and 80 printable characters"));
    }
    let escaped = text.chars().map(|character| match character {
        '&' => "&amp;".to_owned(),
        '<' => "&lt;".to_owned(),
        '>' => "&gt;".to_owned(),
        '"' => "&quot;".to_owned(),
        '\'' => "&apos;".to_owned(),
        _ => character.to_string(),
    }).collect::<String>();
    let font_size = (1_100.0 / (text.chars().count().max(1) as f64 * 0.6))
        .clamp(22.0, 76.0);
    Ok(format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="320" viewBox="0 0 1280 320"><text x="640" y="160" dominant-baseline="middle" text-anchor="middle" font-family="Arial, sans-serif" font-size="{font_size:.1}" font-weight="700" fill="#ffffff" stroke="#000000" stroke-width="7" stroke-linejoin="round" paint-order="stroke">{escaped}</text></svg>"##))
}

#[cfg(test)]
mod text_element_tests {
    use super::text_element_svg;

    #[test]
    fn text_is_escaped_before_svg_rendering() {
        let svg = text_element_svg("A < B & C").unwrap();
        assert!(svg.contains("A &lt; B &amp; C"));
        assert!(!svg.contains("A < B"));
        assert!(text_element_svg("\n").is_err());
    }
}

#[tauri::command]
async fn create_editor_element(
    kind: String, timeline_start_ticks: u64, text: Option<String>, clip_id: Option<String>, app: tauri::AppHandle,
) -> OpResult<EditorEditResult> {
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        create_editor_element_blocking(kind, timeline_start_ticks, text, clip_id, app.clone(), state)
    }).await {
        Ok(result) => result,
        Err(_) => OpResult::err("element creation failed"),
    }
}

fn create_editor_element_blocking(
    kind: String,
    timeline_start_ticks: u64,
    text: Option<String>,
    clip_id: Option<String>,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<EditorEditResult> {
    let _mutation = state.20.lock().unwrap();
    let (name, svg) = if kind == "text" {
        let value = text.unwrap_or_default();
        let svg = match text_element_svg(&value) {
            Ok(svg) => svg,
            Err(error) => return OpResult::err(error),
        };
        (format!("Text: {}", value.trim()), svg)
    } else {
        let Some((name, svg)) = editor_element_definition(&kind) else {
            return OpResult::err("unsupported element type");
        };
        if clip_id.is_some() {
            return OpResult::err("only text elements can be edited this way");
        }
        (name.to_owned(), svg.to_owned())
    };
    let current = match state.10.lock().unwrap().clone() {
        Some(session) => session,
        None => return OpResult::err("no editor project is open"),
    };
    let revision = match current.edit_revision.next() {
        Ok(revision) => revision,
        Err(error) => return OpResult::err(error),
    };
    let output_path = std::path::PathBuf::from(&current.output_path);
    let import_dir = editor_import_directory(&output_path);
    if let Err(error) = std::fs::create_dir_all(&import_dir) {
        return OpResult::err(format!("could not create the element folder: {error}"));
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let destination = import_dir.join(format!("element-{kind}-{nonce}.png"));
    if let Err(error) = kelios_encode::render_svg_asset(svg.as_bytes(), &destination) {
        return OpResult::err(format!("could not render the element: {error:#}"));
    }
    let asset_root = editor_asset_root(&output_path);
    let canonical_root = match asset_root.canonicalize() {
        Ok(path) => path,
        Err(error) => {
            return OpResult::err(format!("could not resolve the project folder: {error}"));
        }
    };
    let relative_path = match destination.canonicalize().ok().and_then(|path| {
        path.strip_prefix(&canonical_root)
            .ok()
            .map(std::path::Path::to_path_buf)
    }) {
        Some(path) => path.to_string_lossy().replace('\\', "/"),
        None => return OpResult::err("could not create a portable element path"),
    };
    let mut edited = current.project.clone();
    let asset_id = format!("asset-element-{nonce}");
    edited.assets.push(ProjectAsset {
        id: asset_id.clone(),
        kind: AssetKind::Image,
        display_name: Some(name.clone()),
        is_element: true,
        generated: true,
        relative_path,
        duration_ticks: if kind == "text" { edited.duration_ticks } else { 5u64.saturating_mul(u64::from(edited.timebase.ticks_per_second)) },
        waveform: None,
    });
    let change = if let Some(clip_id) = clip_id {
        let Some(clip) = edited.tracks.iter_mut()
            .find(|track| track.kind == TrackKind::Stickers)
            .and_then(|track| track.clips.iter_mut().find(|clip| clip.id == clip_id)) else {
            let _ = std::fs::remove_file(&destination);
            return OpResult::err("selected text element is unavailable");
        };
        let previous_is_text = current.project.assets.iter()
            .find(|asset| asset.id == clip.asset_id && asset.generated)
            .and_then(|asset| asset.display_name.as_deref())
            .is_some_and(|name| name.starts_with("Text: "));
        if !previous_is_text {
            let _ = std::fs::remove_file(&destination);
            return OpResult::err("selected element is not editable text");
        }
        clip.asset_id = asset_id;
        edited.validate().map_err(|error| error.to_string())
    } else {
        edited.apply_edit(EditOperation::AddAssetToTimeline {
            asset_id,
            timeline_start_ticks,
            as_element: true,
        }).map_err(|error| error.to_string())
    };
    if let Err(error) = change {
        let _ = std::fs::remove_file(destination);
        return OpResult::err(error);
    }
    if let Err(error) = persist_editor_project(&app, &output_path, &edited) {
        let _ = std::fs::remove_file(destination);
        return OpResult::err(error);
    }
    let mut history = state.12.lock().unwrap();
    history.ensure_project(&current.output_path);
    history.push_undo(EditorHistoryEntry {
        project: current.project,
        label: if kind == "text" { String::from("Changed text overlay") } else { format!("Added {name}") },
    });
    history.redo.clear();
    *state.10.lock().unwrap() = Some(make_revised_editor_session(&app, output_path, edited.clone(), revision));
    OpResult::ok(EditorEditResult {
        project: edited,
        can_undo: true,
        can_redo: false,
    })
}

fn safe_import_filename(value: &str) -> String {
    let cleaned = value
        .chars()
        .map(|character| if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') { character } else { '_' })
        .collect::<String>();
    if cleaned.trim_matches(['.', '_']).is_empty() {
        String::from("media")
    } else {
        cleaned
    }
}
