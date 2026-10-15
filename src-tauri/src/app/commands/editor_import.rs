#[tauri::command]
async fn import_editor_assets(
    kind: String,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<OpResult<EditorEditResult>, String> {
    let expected = match kind.as_str() {
        "media" => "media",
        "video_track" => "media",
        "recording_track" => "recording",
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
    let recording_directory=default_out_dir(&app);
    let files = tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new();
        if expected=="recording" {
            return dialog.set_title("Import a Kelios recording folder").set_directory(recording_directory).pick_folder().map(|folder|vec![folder]);
        }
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
                "recording_track" => "Imported Kelios recording",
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
    if requested_kind=="recording_track" {
        if files.len()!=1 {return Err("Choose one Kelios recording folder.".into());}
        let (edited,mut staged)=stage_kelios_recording_import(output_path,project,&files[0])?;
        persist_editor_project(app,output_path,&edited)?;
        staged.keep=true;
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

/// Owns only a newly created, UUID-named import directory. Failed preparation
/// or persistence removes these copies; it never removes a source recording.
struct RecordingImportFiles { directory:std::path::PathBuf,keep:bool }
struct CheckedRecordingSource {
    asset:ProjectAsset,
    kind:TrackKind,
    visual:kelios_project::VisualAdjustment,
    path:std::path::PathBuf,
    probe:kelios_encode::MediaProbe,
    duration:u64,
    fingerprint:(u64,u128),
}
impl Drop for RecordingImportFiles {
    fn drop(&mut self) {if !self.keep {let _=std::fs::remove_dir_all(&self.directory);}}
}

fn stage_kelios_recording_import(output_path:&std::path::Path,project:&ProjectManifest,source:&std::path::Path)->Result<(ProjectManifest,RecordingImportFiles),String> {
    use std::io::Read;
    let source=source.canonicalize().map_err(|e|format!("Recording folder is unavailable: {e}"))?;
    let root=editor_asset_root(output_path).canonicalize().map_err(|e|e.to_string())?;
    if source==root {return Err("Choose another recording, not the project you are editing.".into());}
    protect_active_recording_path(&source)?;
    let manifest_path=source.join("project.json").canonicalize().map_err(|_|"Choose a finalized Kelios recording folder containing project.json.".to_owned())?;
    if !manifest_path.starts_with(&source) {return Err("Recording metadata points outside its folder.".into());}
    let mut bytes=Vec::new();
    std::fs::File::open(&manifest_path).map_err(|_|"Choose a finalized Kelios recording folder containing project.json.".to_owned())?
        .take(kelios_project::MAX_PROJECT_MANIFEST_BYTES as u64+1).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    if bytes.len()>kelios_project::MAX_PROJECT_MANIFEST_BYTES {return Err("Recording metadata is too large.".into());}
    let recorded=kelios_project::decode_manifest(&bytes,"recording-import").map_err(|e|format!("Could not read recording: {e}"))?;
    if recorded.timebase.ticks_per_second!=kelios_project::TIMELINE_TICKS_PER_SECOND || project.timebase.ticks_per_second!=kelios_project::TIMELINE_TICKS_PER_SECOND {
        return Err("This recording uses an unsupported time format.".into());
    }
    let screen=recorded.canvas_reference_asset().filter(|asset|asset.kind==AssetKind::Video).ok_or("This folder has no original recording video.")?;
    let label=source.file_name().and_then(|name|name.to_str()).unwrap_or("Kelios recording").to_owned();
    let mut sources=vec![(screen.clone(),TrackKind::Screen,kelios_project::VisualAdjustment::default())];
    for kind in [TrackKind::Microphone,TrackKind::SystemAudio,TrackKind::Camera] {
        let clip=recorded.tracks.iter().filter(|track|track.kind==kind).find_map(|track|track.clips.first());
        let stable_id=format!("asset-{}",kind.stable_name());
        let Some(stored)=recorded.assets.iter().find(|asset|asset.id==stable_id)
            .or_else(||clip.and_then(|clip|recorded.assets.iter().find(|asset|asset.id==clip.asset_id))) else {continue;};
        let asset=if kind==TrackKind::Camera {stored}else{recorded.original_audio_asset(&stored.id)?};
        let mut visual=clip.map(|clip|clip.visual).unwrap_or_else(||kelios_project::VisualAdjustment {mask:kelios_project::VisualMask::Circle,..Default::default()});
        if kind==TrackKind::Camera {
            // Keep the recorded camera placement as an independent media layer.
            // Source-clock editor cuts/effects in the other project are not merged.
            visual.entrance_animation=kelios_project::ElementAnimation::None;
            visual.exit_animation=kelios_project::ElementAnimation::None;
        }
        sources.push((asset.clone(),kind,visual));
    }
    // Validate every source before copying. Canonical containment also rejects
    // symlink/junction escapes from a user-selected recording directory.
    let mut checked=Vec::new();
    let mut total=0u64;
    for (asset,kind,visual) in sources {
        let path=source.join(&asset.relative_path).canonicalize().map_err(|e|format!("Recording media is missing: {e}"))?;
        if !path.starts_with(&source) {return Err("Recording media points outside its folder.".into());}
        protect_active_recording_path(&path)?;
        let fingerprint=source_fingerprint(&path)?;
        let metadata=path.metadata().map_err(|e|e.to_string())?;
        total=total.checked_add(metadata.len()).ok_or("Recording is too large.")?;
        if !metadata.is_file() || total>20*1024*1024*1024 {return Err("Recording exceeds the 20 GB import limit.".into());}
        let probe=kelios_encode::probe_media(&path).map_err(|e|format!("Could not read recording media: {e:#}"))?;
        if (kind==TrackKind::Screen || kind==TrackKind::Camera) && (probe.width.is_none() || probe.height.is_none())
            || matches!(kind,TrackKind::Microphone|TrackKind::SystemAudio) && !probe.has_audio {
            return Err("A recording track has no usable media stream.".into());
        }
        let duration=kelios_project::seconds_to_ticks(probe.duration_s);
        if duration==0 {return Err("A recording track has no usable duration.".into());}
        checked.push(CheckedRecordingSource {asset,kind,visual,path,probe,duration,fingerprint});
    }
    let import_root=editor_import_directory(output_path);
    let parent=import_root.ancestors().find(|path|path.exists()).ok_or("Project media folder is unavailable.")?
        .canonicalize().map_err(|e|e.to_string())?;
    if !parent.starts_with(&root) {return Err("Recording import folder points outside the project.".into());}
    std::fs::create_dir_all(&import_root).map_err(|e|e.to_string())?;
    if !import_root.canonicalize().map_err(|e|e.to_string())?.starts_with(&root) {return Err("Recording import folder points outside the project.".into());}
    let id=uuid::Uuid::new_v4().simple().to_string();
    let directory=import_root.join(format!("recording-{id}"));
    std::fs::create_dir(&directory).map_err(|e|e.to_string())?;
    let staged=RecordingImportFiles {directory:directory.clone(),keep:false};
    let directory=directory.canonicalize().map_err(|e|e.to_string())?;
    if !directory.starts_with(&root) {return Err("Recording import escaped the project folder.".into());}
    let mut edited=project.clone();
    let start=edited.tracks.iter().filter(|track|track.kind==TrackKind::Screen).flat_map(|track|&track.clips)
        .map(|clip|clip.timeline_start_ticks.saturating_add(clip.duration_ticks)).max().unwrap_or(0);
    let has_sidecar_audio=checked.iter().any(|source|matches!(source.kind,TrackKind::Microphone|TrackKind::SystemAudio));
    let screen_probe=&checked.first().ok_or("The recording has no video source.")?.probe;
    let source_aspect=f64::from(screen_probe.width.unwrap_or(16))/f64::from(screen_probe.height.unwrap_or(9).max(1));
    for (index,CheckedRecordingSource {asset,kind,mut visual,path,probe,duration,fingerprint}) in checked.into_iter().enumerate() {
        let extension=path.extension().and_then(|e|e.to_str()).unwrap_or("media");
        let destination=directory.join(format!("{}.{extension}",kind.stable_name()));
        std::fs::copy(&path,&destination).map_err(|e|format!("Could not copy recording media: {e}"))?;
        if source_fingerprint(&path)?!=fingerprint || destination.metadata().map_err(|e|e.to_string())?.len()!=fingerprint.0 {
            return Err("Recording media changed during import. Try again when it is no longer being modified.".into());
        }
        let relative=destination.strip_prefix(&root).map_err(|_|"Invalid import folder.")?.to_string_lossy().replace('\\',"/");
        let asset_id=format!("recording-{id}-{index}");
        let audio=matches!(kind,TrackKind::Microphone|TrackKind::SystemAudio);
        edited.assets.push(ProjectAsset {id:asset_id.clone(),kind:if audio {AssetKind::Audio}else{AssetKind::Video},display_name:Some(if kind==TrackKind::Screen {label.clone()}else{format!("{label} · {}",kind.display_name())}),is_element:false,generated:false,relative_path:relative.clone(),duration_ticks:duration,
            waveform:if audio {kelios_encode::summarize_media_audio(&destination).unwrap_or(None)}else{None}});
        if kind==TrackKind::Screen {
            edited.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:asset_id.clone()}).map_err(|e|e.to_string())?;
            if probe.has_audio {
                edited.register_imported_video_audio(&asset_id,None);
                let clip=edited.tracks.iter_mut().filter(|track|track.kind==TrackKind::Screen).flat_map(|track|&mut track.clips).find(|clip|clip.asset_id==asset_id).ok_or("Imported video clip is unavailable.")?;
                clip.audio.muted=true;
                if !has_sidecar_audio {
                    let mut embedded=asset.clone();embedded.id=format!("{asset_id}-separate-audio");embedded.kind=AssetKind::Audio;embedded.relative_path=relative;embedded.display_name=Some(format!("{label} · Audio"));embedded.generated=false;embedded.is_element=false;embedded.duration_ticks=duration;
                    let embedded_id=embedded.id.clone();edited.assets.push(embedded);
                    edited.apply_edit(EditOperation::AddAssetToTimeline {asset_id:embedded_id,timeline_start_ticks:start,as_element:false}).map_err(|e|e.to_string())?;
                }
            }
        } else {
            if kind==TrackKind::Camera {visual.composition=Some(visual.composition.unwrap_or_else(||kelios_project::default_camera_composition(visual.mask,source_aspect)));}
            edited.duration_ticks=edited.duration_ticks.max(start.checked_add(duration).ok_or("Recording timing is too large.")?);
            edited.tracks.push(kelios_project::ProjectTrack {id:format!("track-recording-{id}-{index}"),kind:if audio {TrackKind::Audio}else{TrackKind::Media},name:format!("{label} · {}",kind.display_name()),muted:false,
                clips:vec![kelios_project::TimelineClip {id:format!("clip-recording-{id}-{index}"),asset_id,timeline_start_ticks:start,source_start_ticks:0,duration_ticks:duration,source_duration_ticks:None,speed_milli:1000,visual,audio:kelios_project::AudioAdjustment {muted:!audio,..Default::default()},transition_out:None}]});
        }
    }
    edited.validate().map_err(|e|format!("Imported recording is invalid: {e}"))?;
    Ok((edited,staged))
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
    text_element_svg_with_font(text, "Arial")
}

fn text_element_svg_with_font(text: &str, font_family: &str) -> Result<String, String> {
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
    let font_family = element_font_attribute(font_family);
    let font_size = fitted_element_font_size(&escaped, &font_family, 1100.0, 76.0)?;
    Ok(format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="320" viewBox="0 0 1280 320"><text x="640" y="160" dominant-baseline="middle" text-anchor="middle" font-family="{font_family}" font-size="{font_size:.1}" font-weight="700" fill="#ffffff" stroke="#000000" stroke-width="7" stroke-linejoin="round" paint-order="stroke">{escaped}</text></svg>"##))
}

fn escape_element_xml(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
        .replace('"', "&quot;").replace('\'', "&apos;")
}

fn styled_text_element_svg(text: &str, font: &str, style: &kelios_project::ElementTextStyle) -> Result<String,String> {
    let text=text.trim();
    if !style.is_valid() || text.is_empty() || text.chars().count()>80
        || text.chars().any(|c|c.is_control() && c!='\n') || text.lines().count()>4 {
        return Err("Use 1–80 characters, up to four lines, and valid text settings.".into());
    }
    let font=element_font_attribute(font);
    let lines=text.lines().collect::<Vec<_>>();
    let mut size=f64::from(style.font_size);
    for line in &lines {
        let width=(1100.0-f64::from(style.letter_spacing.max(0))*line.chars().count().saturating_sub(1) as f64).max(100.0);
        size=size.min(fitted_element_font_size(&escape_element_xml(line),&font,width,size)?);
    }
    let spacing=f64::from(style.line_height_percent)/100.0;
    size=size.min(260.0/(1.0+lines.len().saturating_sub(1) as f64*spacing));
    let block=size*(1.0+lines.len().saturating_sub(1) as f64*spacing);
    let top=match style.vertical_alignment.as_str(){"top"=>30.0,"bottom"=>290.0-block,_=>(320.0-block)/2.0};
    let (x,anchor)=match style.alignment.as_str(){"left"=>(90,"start"),"right"=>(1190,"end"),_=>(640,"middle")};
    let spans=lines.iter().enumerate().map(|(i,line)|format!(r#"<tspan x="{x}" y="{:.1}">{}</tspan>"#,top+size/2.0+i as f64*size*spacing,escape_element_xml(line))).collect::<String>();
    let italic=if style.italic{"italic"}else{"normal"};
    let stroke=if style.effect=="outline" {r##"stroke="#000000" stroke-width="7" stroke-linejoin="round" paint-order="stroke""##}else{""};
    let shadow=if style.effect=="shadow" {format!(r##"<text transform="translate(4 5)" fill="#000000" opacity=".65">{spans}</text>"##)}else{String::new()};
    Ok(format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="320" viewBox="0 0 1280 320"><g dominant-baseline="middle" text-anchor="{anchor}" font-family="{font}" font-size="{size:.1}" font-weight="{}" font-style="{italic}" letter-spacing="{}">{shadow}<text fill="#{:06x}" {stroke}>{spans}</text></g></svg>"##,style.weight,style.letter_spacing,style.color_rgb))
}

#[cfg(test)]
mod styled_text_tests {
    use super::*;
    #[test]
    fn styled_text_escapes_and_outlines_multiline_portable_artwork() {
        let mut style=kelios_project::ElementTextStyle::default();
        style.font_size=24;style.weight=400;style.alignment="left".into();
        style.color_rgb=0x123456;style.effect="shadow".into();style.italic=true;
        let svg=styled_text_element_svg("Hello & <friends>\nSecond line","Arial",&style).unwrap();
        assert!(svg.contains("&amp; &lt;friends&gt;"));
        assert!(svg.contains("text-anchor=\"start\""));
        assert!(svg.contains("font-style=\"italic\""));
        assert!(svg.contains("#123456"));
        assert!(svg.contains("translate(4 5)"));
        let (outlined,bounds)=kelios_encode::outline_element_svg(svg.as_bytes()).unwrap();
        assert!(!outlined.contains("<text"));assert!(bounds[2]>0 && bounds[3]>0);
        for text in ["", "\u{0}", "one\ntwo\nthree\nfour\nfive"] {assert!(styled_text_element_svg(text,"Arial",&style).is_err());}
        style.font_size=0;assert!(styled_text_element_svg("Hello","Arial",&style).is_err());
    }
}

fn element_font_attribute(font: &str) -> String {
    escape_element_xml(&format!("\"{}\", sans-serif", font.replace('\\', "\\\\").replace('"', "\\\"")))
}

fn fitted_element_font_size(escaped_text: &str, escaped_font: &str, width: f64, maximum: f64) -> Result<f64, String> {
    let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="4096" height="512"><text x="0" y="200" font-family="{escaped_font}" font-size="{maximum}" font-weight="700">{escaped_text}</text></svg>"##);
    let measured = kelios_encode::svg_text_width(svg.as_bytes()).map_err(|error| error.to_string())?;
    if measured <= 0.0 { return Err("This text could not be rendered with the selected font.".into()); }
    Ok(maximum * (width / measured).min(1.0))
}

#[cfg(test)]
fn shape_text_svg(kind: &str, text: &str, font: &str) -> Result<String, String> {
    shape_text_svg_sized(kind, text, font, 100)
}

fn shape_text_svg_sized(kind: &str, text: &str, font: &str, text_size_percent: u16) -> Result<String, String> {
    if text_size_percent == 0 { return Err("Text size must be greater than zero.".into()); }
    let (_, base) = editor_element_definition(kind).ok_or("unsupported shape")?;
    if text.chars().count() > 80 || text.chars().any(char::is_control) { return Err("Use up to 80 printable characters.".into()); }
    if text.trim().is_empty() { return Ok(base.to_owned()); }
    let (x, y, width, columns, height) = match kind {
        "circle" => (256.0, 256.0, 310.0, 22, 280.0),
        "star" => (256.0, 266.0, 170.0, 16, 120.0),
        "arrow" => (240.0, 160.0, 350.0, 26, 72.0),
        "callout" => (320.0, 174.0, 500.0, 32, 230.0),
        _ => (320.0, 180.0, 520.0, 32, 260.0),
    };
    let chars = text.trim().chars().collect::<Vec<_>>();
    let lines = chars.chunks(columns).map(|line| line.iter().collect::<String>().trim().to_owned()).filter(|line| !line.is_empty()).collect::<Vec<_>>();
    let font = element_font_attribute(font);
    let mut size = 48.0f64;
    for line in &lines {
        size = size.min(fitted_element_font_size(&escape_element_xml(line), &font, width, 48.0)?);
    }
    size = size.min(height / (lines.len() as f64 * 1.15));
    size *= f64::from(text_size_percent) / 100.0;
    let mut markup = String::new();
    for (index, line) in lines.iter().enumerate() {
        let line_y = y + (index as f64 - (lines.len() - 1) as f64 / 2.0) * size * 1.15;
        markup.push_str(&format!(r##"<text x="{x}" y="{line_y:.2}" dominant-baseline="middle" text-anchor="middle" font-family="{font}" font-size="{size:.2}" font-weight="700" fill="#152435">{}</text>"##, escape_element_xml(line)));
    }
    let clip_x = x - width / 2.0;
    let clip_y = y - height / 2.0;
    Ok(base.replace("</svg>", &format!(r#"<defs><clipPath id="shape-label-area"><rect x="{clip_x}" y="{clip_y}" width="{width}" height="{height}"/></clipPath></defs><g clip-path="url(#shape-label-area)">{markup}</g></svg>"#)))
}

#[tauri::command]
async fn list_editor_fonts() -> OpResult<Vec<String>> {
    match tauri::async_runtime::spawn_blocking(kelios_encode::system_font_families).await {
        Ok(fonts) => OpResult::ok(fonts), Err(error) => OpResult::err(format!("Could not load system fonts: {error}")),
    }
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

    #[test]
    fn system_fonts_and_all_shape_labels_render_without_markup_injection() {
        let fonts = kelios_encode::system_font_families();
        let font = fonts.first().expect("Windows must expose installed fonts");
        let svg = super::text_element_svg_with_font("Hello world", font).unwrap();
        assert!(svg.contains(&super::escape_element_xml(font)));
        for kind in ["rectangle", "circle", "arrow", "star", "callout"] {
            let svg = super::shape_text_svg(kind, "A < B & C", font).unwrap();
            assert!(svg.contains("A &lt; B &amp; C"));
            assert!(svg.contains("<text "));
            assert!(kelios_encode::svg_text_width(svg.as_bytes()).unwrap() > 0.0);
            assert!(!super::shape_text_svg(kind, "", font).unwrap().contains("<text "));
        }
        assert!(super::shape_text_svg("rectangle", &"W".repeat(81), font).is_err());
        assert!(super::shape_text_svg("rectangle", "bad\ntext", font).is_err());
    }

    #[test]
    fn shape_label_size_changes_without_resizing_the_shape() {
        let font = kelios_encode::system_font_families().into_iter().next().unwrap();
        let normal = super::shape_text_svg_sized("rectangle", "Hi", &font, 100).unwrap();
        let bigger = super::shape_text_svg_sized("rectangle", "Hi", &font, 200).unwrap();
        assert!(normal.contains("font-size=\"48.00\""));
        assert!(bigger.contains("font-size=\"96.00\""));
        assert!(normal.contains("width=\"616\" height=\"336\""));
        assert!(bigger.contains("width=\"616\" height=\"336\""));
        assert!(bigger.contains("clip-path=\"url(#shape-label-area)\""));
        assert!(super::shape_text_svg_sized("rectangle", "Hi", &font, 0).is_err());
    }
}

#[tauri::command]
async fn create_editor_element(
    kind: String, timeline_start_ticks: u64, text: Option<String>, clip_id: Option<String>, font_family: Option<String>, text_size_percent: Option<u16>, text_style: Option<kelios_project::ElementTextStyle>, app: tauri::AppHandle,
) -> OpResult<EditorEditResult> {
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        create_editor_element_blocking(kind, timeline_start_ticks, text, clip_id, font_family, text_size_percent, text_style, app.clone(), state)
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
    font_family: Option<String>,
    text_size_percent: Option<u16>,
    text_style: Option<kelios_project::ElementTextStyle>,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<EditorEditResult> {
    let _mutation = state.20.lock().unwrap();
    let text_style = text_style.unwrap_or_default();
    if !text_style.is_valid() { return OpResult::err("Choose valid text appearance settings."); }
    let text_size_percent = if kind == "text" { 100 } else { text_size_percent.unwrap_or(100) };
    if text_size_percent == 0 { return OpResult::err("Text size must be greater than zero."); }
    let fonts = kelios_encode::system_font_families();
    let font_family = match font_family {
        Some(font) => match fonts.iter().find(|family| family.eq_ignore_ascii_case(&font)) {
            Some(family) => family.clone(), None => return OpResult::err("That font is not installed. Choose an available system font."),
        },
        None => fonts.iter().find(|family| family.as_str() == "Arial").or_else(|| fonts.first()).cloned().unwrap_or_default(),
    };
    if font_family.is_empty() { return OpResult::err("No system fonts are available."); }
    let element_text = text.as_deref().map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned);
    let (name, svg) = if kind == "text" {
        let value = text.unwrap_or_default();
        let svg = match styled_text_element_svg(&value, &font_family, &text_style) {
            Ok(svg) => svg,
            Err(error) => return OpResult::err(error),
        };
        (format!("Text: {}", value.trim()), svg)
    } else {
        let Some((name, _)) = editor_element_definition(&kind) else {
            return OpResult::err("unsupported element type");
        };
        let svg = match shape_text_svg_sized(&kind, element_text.as_deref().unwrap_or(""), &font_family, text_size_percent) {
            Ok(svg) => svg, Err(error) => return OpResult::err(error),
        };
        (name.to_owned(), svg)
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
    let destination = import_dir.join(format!("element-{kind}-{nonce}.svg"));
    let (outlined, bounds) = match kelios_encode::outline_element_svg(svg.as_bytes()) {
        Ok(result) => result, Err(error) => return OpResult::err(format!("could not outline the element: {error:#}")),
    };
    if let Err(error) = std::fs::write(&destination, outlined.as_bytes()) {
        return OpResult::err(format!("could not save the vector element: {error}"));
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
    let element_duration = clip_id.as_ref()
        .and_then(|id| current.project.tracks.iter().flat_map(|track| &track.clips).find(|clip| &clip.id == id))
        .and_then(|clip| current.project.assets.iter().find(|asset| asset.id == clip.asset_id))
        .map(|asset| asset.duration_ticks)
        .unwrap_or(edited.duration_ticks);
    edited.assets.push(ProjectAsset {
        id: asset_id.clone(),
        kind: AssetKind::Image,
        display_name: Some(name.clone()),
        is_element: true,
        generated: true,
        relative_path,
        duration_ticks: element_duration,
        waveform: None,
    });
    edited.element_designs.insert(asset_id.clone(), kelios_project::ElementDesign {
        kind: kind.clone(), text: element_text, font_family, text_size_percent, text_style, bounds:Some(bounds),
    });
    let change = if let Some(clip_id) = clip_id {
        let Some(clip) = edited.tracks.iter_mut()
            .filter(|track| track.kind == TrackKind::Stickers)
            .flat_map(|track| track.clips.iter_mut()).find(|clip| clip.id == clip_id) else {
            let _ = std::fs::remove_file(&destination);
            return OpResult::err("selected text element is unavailable");
        };
        let previous_is_text = current.project.assets.iter()
            .find(|asset| asset.id == clip.asset_id && asset.generated)
            .and_then(|asset| asset.display_name.as_deref())
            .is_some_and(|name| name.starts_with("Text: "));
        let previous_kind = current.project.element_designs.get(&clip.asset_id).map(|design| design.kind.as_str());
        if previous_kind != Some(kind.as_str()) && !(kind == "text" && previous_is_text) {
            let _ = std::fs::remove_file(&destination);
            return OpResult::err("selected element does not match this editable shape or text");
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

#[cfg(test)]
mod recording_import_tests {
    use super::*;
    fn ffmpeg(args:&[&str],output:&std::path::Path) {
        let executable=std::env::var_os("KELIOS_FFMPEG").unwrap_or_else(||"ffmpeg".into());
        let mut command=std::process::Command::new(executable);
        #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
        let result=command.args(["-v","error","-nostdin"]).args(args).arg(output).output().unwrap();
        assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    }
    fn recording(root:&std::path::Path)->ProjectManifest {
        ffmpeg(&["-f","lavfi","-i","color=c=blue:s=320x180:r=10:d=2","-c:v","libx264","-pix_fmt","yuv420p"],&root.join("screen.mp4"));
        ffmpeg(&["-f","lavfi","-i","color=c=red:s=80x80:r=10:d=2","-c:v","libx264","-pix_fmt","yuv420p"],&root.join("camera.mp4"));
        for (name,frequency) in [("microphone.wav","sine=frequency=440:duration=2"),("system.wav","sine=frequency=880:duration=2")] {
            ffmpeg(&["-f","lavfi","-i",frequency,"-c:a","pcm_s16le"],&root.join(name));
        }
        let mut project=ProjectManifest::new("recording-source",2.0,10);
        for (kind,path) in [(TrackKind::Screen,"screen.mp4"),(TrackKind::Microphone,"microphone.wav"),(TrackKind::SystemAudio,"system.wav"),(TrackKind::Camera,"camera.mp4")] {project.add_recording_track(kind,path);}
        project.set_camera_mask(kelios_project::VisualMask::Circle);
        std::fs::write(root.join("project.json"),kelios_project::encode_manifest(&project).unwrap()).unwrap();
        project
    }
    #[test]
    fn recording_import_copies_raw_tracks_independently_and_exports_them_without_changing_source() {
        let source=tempfile::tempdir().unwrap();
        let original=recording(source.path());
        let before=["screen.mp4","camera.mp4","microphone.wav","system.wav","project.json"].map(|name|std::fs::read(source.path().join(name)).unwrap());
        let destination=tempfile::tempdir().unwrap();
        std::fs::copy(source.path().join("screen.mp4"),destination.path().join("screen.mp4")).unwrap();
        let mut project=ProjectManifest::new("recording-target",1.0,30);
        project.add_recording_track(TrackKind::Screen,"screen.mp4");
        let base=project.clone();
        let (mut edited,staged)=stage_kelios_recording_import(destination.path(),&project,source.path()).unwrap();
        assert_eq!(project,base);
        assert_eq!(edited.frame_rate,base.frame_rate);
        assert_eq!(edited.recording_source_asset_id,base.recording_source_asset_id);
        assert_eq!(edited.tracks[0].clips.len(),2);
        let audio=edited.tracks.iter().filter(|track|track.kind==TrackKind::Audio).collect::<Vec<_>>();
        assert_eq!(audio.len(),2);
        for track in &audio {assert_eq!(track.clips[0].timeline_start_ticks,1_000_000);assert_eq!(track.clips[0].source_start_ticks,0);assert_eq!(track.clips[0].duration_ticks,2_000_000);}
        let microphone=audio.iter().find(|track|track.name.ends_with("Microphone")).unwrap().clips[0].id.clone();
        let camera=edited.tracks.iter().find(|track|track.kind==TrackKind::Media).unwrap().clips[0].clone();
        assert!(camera.visual.composition.is_some());
        assert_eq!(camera.visual.mask,kelios_project::VisualMask::Circle);
        assert_eq!(edited.assets.len(),base.assets.len()+4);
        edited.apply_edit(EditOperation::TrimEnd {clip_id:microphone,delta_ticks:500_000}).unwrap();
        let output=destination.path().join("export.mp4");
        kelios_encode::export_editor_project(kelios_encode::EditorExportRequest {project:edited.clone(),assets:edited.assets.iter().map(|asset|(asset.id.clone(),destination.path().join(&asset.relative_path))).collect(),destination:output.clone(),quality:kelios_encode::EditorExportQuality::Original},
            kelios_encode::EditorExportControl {cancel:Arc::new(AtomicBool::new(false)),progress_milli:Arc::new(AtomicU64::new(0))}).unwrap();
        let probe=kelios_encode::probe_media(&output).unwrap();
        assert!(probe.has_audio);
        assert_eq!((probe.width,probe.height),(Some(320),Some(180)));
        assert_eq!(probe.fps,30);
        assert!((probe.duration_s-3.0).abs()<0.1);
        let rect=camera.visual.composition.unwrap();
        let mut command=std::process::Command::new(std::env::var_os("KELIOS_FFMPEG").unwrap_or_else(||"ffmpeg".into()));
        #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
        let frame=command.args(["-v","error","-ss","1.5","-i"]).arg(output).args(["-frames:v","1","-f","rawvideo","-pix_fmt","rgb24","pipe:1"]).output().unwrap();
        assert!(frame.status.success());assert_eq!(frame.stdout.len(),320*180*3);
        let x=(u32::from(rect.x_milli)*320/1000+u32::from(rect.width_milli)*320/2000) as usize;
        let y=(u32::from(rect.y_milli)*180/1000+u32::from(rect.height_milli)*180/2000) as usize;
        assert!(frame.stdout[(y*320+x)*3]>180,"Imported camera must be visible in export");
        assert_eq!(["screen.mp4","camera.mp4","microphone.wav","system.wav","project.json"].map(|name|std::fs::read(source.path().join(name)).unwrap()),before);
        assert_eq!(kelios_project::decode_manifest(&kelios_project::encode_manifest(&edited).unwrap(),"reopen").unwrap(),edited);
        assert_eq!(original.assets.len(),4);
        let copied=staged.directory.clone();drop(staged);
        assert!(!copied.exists(),"An uncommitted import must roll back its copied files");
        assert!(source.path().join("microphone.wav").is_file());
    }
    #[test]
    fn recording_import_rejects_self_and_missing_sources_before_publication() {
        let source=tempfile::tempdir().unwrap();
        let project=recording(source.path());
        assert!(stage_kelios_recording_import(source.path(),&project,source.path()).err().unwrap().contains("another recording"));
        let target=tempfile::tempdir().unwrap();
        std::fs::remove_file(source.path().join("microphone.wav")).unwrap();
        assert!(stage_kelios_recording_import(target.path(),&project,source.path()).is_err());
        assert!(!target.path().join("assets/imports").exists());
        assert!(source.path().join("project.json").is_file());
    }
}
