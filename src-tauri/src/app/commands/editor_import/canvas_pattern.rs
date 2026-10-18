use super::*;

pub(super) struct StagedPattern {
    path: std::path::PathBuf,
    directory: std::path::PathBuf,
    pub(super) keep: bool,
}

impl Drop for StagedPattern {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_file(&self.path);
            let _ = std::fs::remove_dir(&self.directory);
        }
    }
}

pub(super) fn stage_pattern(
    output: &std::path::Path, project: &ProjectManifest, files: &[std::path::PathBuf],
) -> Result<(ProjectManifest, StagedPattern), String> {
    if files.len() != 1 { return Err("Choose one logo image.".into()); }
    let source = &files[0];
    let extension = source.extension().and_then(|value|value.to_str()).unwrap_or_default().to_ascii_lowercase();
    if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp") {
        return Err("Choose a PNG, JPG, WebP, or BMP logo image.".into());
    }
    let root = editor_asset_root(output).canonicalize().map_err(|error|error.to_string())?;
    let directory = editor_import_directory(output);
    std::fs::create_dir_all(&directory).map_err(|error|error.to_string())?;
    let directory = directory.canonicalize().map_err(|error|error.to_string())?;
    if !directory.starts_with(&root) { return Err("Pattern import escaped the project folder.".into()); }
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map_err(|error|error.to_string())?.as_nanos();
    let directory = directory.join(format!("canvas-pattern-{nonce}"));
    // Exclusive directory ownership makes rollback safe even on name collision.
    std::fs::create_dir(&directory).map_err(|error|error.to_string())?;
    let path = directory.join("logo.png");
    let staged = StagedPattern { path: path.clone(), directory, keep: false };
    kelios_encode::normalize_canvas_pattern(source, &path).map_err(|error|format!("{error:#}"))?;
    let id = format!("asset-canvas-pattern-{nonce}");
    let mut next = project.clone();
    next.assets.push(ProjectAsset {
        id: id.clone(), kind: AssetKind::Image,
        display_name: source.file_name().and_then(|name|name.to_str()).map(str::to_owned),
        is_element: true, generated: false,
        relative_path: path.strip_prefix(&root).map_err(|error|error.to_string())?.to_string_lossy().replace('\\', "/"),
        duration_ticks: u64::from(project.timebase.ticks_per_second) * 5, waveform: None,
    });
    let mut settings = project.canvas_pattern.clone().unwrap_or_else(||kelios_project::CanvasPattern::new(id.clone()));
    settings.asset_id = id;
    next.apply_edit(EditOperation::SetCanvasPattern { settings: Some(settings) }).map_err(|error|error.to_string())?;
    Ok((next, staged))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn logo(root: &std::path::Path) -> std::path::PathBuf {
        let path=root.join("brand.png");
        kelios_encode::render_svg_asset(br##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32"><rect x="16" y="8" width="32" height="16" fill="#ff0000"/></svg>"##,&path).unwrap();
        path
    }

    #[test]
    fn pattern_import_is_owned_undo_safe_and_rolls_back_unpublished_files() {
        let source=tempfile::tempdir().unwrap();let target=tempfile::tempdir().unwrap();
        let path=logo(source.path());let before=std::fs::read(&path).unwrap();
        let mut project=ProjectManifest::new("brand",2.0,30);
        project.add_recording_track(TrackKind::Screen,"screen.mp4");
        let (edited,mut staged)=stage_pattern(target.path(),&project,&[path.clone()]).unwrap();
        assert_eq!(edited.tracks,project.tracks);assert_eq!(edited.duration_ticks,project.duration_ticks);
        assert_eq!(edited.output_canvas.background_rgb,0);assert!(staged.path.is_file());
        assert_eq!(std::fs::read(&path).unwrap(),before);
        let asset=edited.assets.last().unwrap();assert!(!std::path::Path::new(&asset.relative_path).is_absolute());
        assert_eq!(target.path().join(&asset.relative_path).canonicalize().unwrap(),staged.path);
        assert_eq!(kelios_project::decode_manifest(&kelios_project::encode_manifest(&edited).unwrap(),"open").unwrap(),edited);
        staged.keep=true;let kept=staged.path.clone();drop(staged);
        let (replaced,unpublished)=stage_pattern(target.path(),&edited,&[path.clone()]).unwrap();
        assert_ne!(replaced.canvas_pattern,edited.canvas_pattern);
        assert_eq!(replaced.assets.len(),edited.assets.len()+1);
        let rollback=unpublished.path.clone();let directory=unpublished.directory.clone();drop(unpublished);
        assert!(!rollback.exists());assert!(!directory.exists());assert!(kept.is_file());
        assert_eq!(std::fs::read(path).unwrap(),before);
    }

    #[test]
    fn invalid_images_and_empty_selection_publish_nothing() {
        let root=tempfile::tempdir().unwrap();let source=tempfile::tempdir().unwrap();
        let project=ProjectManifest::new("invalid",1.0,30);
        assert!(stage_pattern(root.path(),&project,&[]).is_err());
        let path=source.path().join("broken.png");std::fs::write(&path,b"invalid").unwrap();
        assert!(stage_pattern(root.path(),&project,&[path.clone()]).is_err());
        let imports=editor_import_directory(root.path());
        assert_eq!(std::fs::read_dir(imports).unwrap().count(),0,"Failed decodes must not leave a staged image/version");
        assert_eq!(std::fs::read(path).unwrap(),b"invalid");assert!(project.canvas_pattern.is_none());
    }
}
