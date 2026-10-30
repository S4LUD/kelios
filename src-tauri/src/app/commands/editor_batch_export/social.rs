use super::*;

pub(super) async fn preview_social_versions(
    path: String,
    formats: Vec<String>,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<Vec<SocialPreview>> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted main window required.");
    }
    let access = native_feature_access(&app).await;
    if let Err(e) = access.require(feature_policy::Feature::CreatorTools) {
        return OpResult::err(e);
    }
    let preview_quality =
        match normalize_export_quality(kelios_encode::EditorExportQuality::Standard, access) {
            Ok(quality) => quality,
            Err(error) => return OpResult::err(error),
        };
    if formats.is_empty()
        || formats.len() > 3
        || formats
            .iter()
            .any(|f| !matches!(f.as_str(), "wide" | "square" | "portrait"))
    {
        return OpResult::err("Choose social formats to preview.");
    }
    tauri::async_runtime::spawn_blocking(move || {
        let result = (|| -> Result<Vec<SocialPreview>, String> {
            use base64::Engine;
            let root = default_out_dir(&app)
                .canonicalize()
                .map_err(|_| "Recordings folder is unavailable.")?;
            let selected = PathBuf::from(path);
            if editor_is_link(
                &std::fs::symlink_metadata(&selected).map_err(|_| "Project is unavailable.")?,
            ) {
                return Err("Linked projects are not supported.".into());
            }
            let selected = selected
                .canonicalize()
                .map_err(|_| "Project is unavailable.")?;
            if selected.parent() != Some(root.as_path()) {
                return Err("Choose a saved Kelios project.".into());
            }
            let (project_root, mut project) = read_editor_project(&selected)?;
            prepare_export_features(&mut project, access, false).map_err(str::to_owned)?;
            let mut assets = Vec::new();
            let mut dimensions = std::collections::HashMap::new();
            let mut leases = Vec::new();
            for asset in &project.assets {
                let path = editor_scoped_path(&project_root, &asset.relative_path, false)?;
                let mut options = OpenOptions::new();
                options.read(true);
                #[cfg(windows)]
                {
                    use std::os::windows::fs::OpenOptionsExt;
                    options.share_mode(1).custom_flags(0x00200000);
                }
                leases.push(
                    options
                        .open(&path)
                        .map_err(|_| "A preview source is busy or unavailable.")?,
                );
                if matches!(asset.kind, AssetKind::Video | AssetKind::Image) {
                    let probe = kelios_encode::probe_media(&path)
                        .map_err(|_| "Could not inspect a visual source.")?;
                    if let (Some(w), Some(h)) = (probe.width, probe.height) {
                        dimensions.insert(asset.id.clone(), (w, h));
                    }
                }
                assets.push((asset.id.clone(), path));
            }
            let temporary = std::env::temp_dir()
                .join(format!("kelios-social-preview-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&temporary).map_err(|_| "Could not create preview storage.")?;
            struct Cleanup(PathBuf);
            impl Drop for Cleanup {
                fn drop(&mut self) {
                    let _ = std::fs::remove_dir_all(&self.0);
                }
            }
            let _cleanup = Cleanup(temporary.clone());
            let mut previews = Vec::new();
            for format in formats {
                let aspect = match format.as_str() {
                    "wide" => kelios_project::OutputAspect::Wide,
                    "square" => kelios_project::OutputAspect::Square,
                    _ => kelios_project::OutputAspect::Portrait,
                };
                let mut sample = kelios_project::social_version(&project, aspect, &dimensions)?;
                // This is a single visual thumbnail, not the rendered version.
                sample.timeline_pauses.clear();
                let first = sample
                    .tracks
                    .iter()
                    .filter(|t| matches!(t.kind, TrackKind::Screen | TrackKind::Media))
                    .flat_map(|t| &t.clips)
                    .map(|c| c.timeline_start_ticks)
                    .min()
                    .ok_or("No visual clip is available.")?;
                if first > 0 {
                    sample
                        .apply_edit(EditOperation::DeleteRange {
                            start_ticks: 0,
                            end_ticks: first,
                        })
                        .map_err(|e| e.to_string())?;
                }
                let end = (u64::from(sample.timebase.ticks_per_second) * 3 / 10)
                    .min(sample.duration_ticks);
                if end < sample.duration_ticks {
                    let duration = sample.duration_ticks;
                    sample
                        .apply_edit(EditOperation::DeleteRange {
                            start_ticks: end,
                            end_ticks: duration,
                        })
                        .map_err(|e| e.to_string())?;
                }
                let video = temporary.join(format!("{format}.mp4"));
                let image = temporary.join(format!("{format}.jpg"));
                kelios_encode::export_editor_project(
                    kelios_encode::EditorExportRequest {
                        project: sample,
                        assets: assets.clone(),
                        destination: video.clone(),
                        quality: preview_quality,
                    },
                    kelios_encode::EditorExportControl {
                        cancel: Arc::new(AtomicBool::new(false)),
                        progress_milli: Arc::new(AtomicU64::new(0)),
                    },
                )
                .map_err(|_| "Could not render the social preview.")?;
                kelios_encode::generate_media_thumbnail(&video, &image)
                    .map_err(|_| "Could not prepare the preview image.")?;
                previews.push(SocialPreview {
                    format,
                    image: format!(
                        "data:image/jpeg;base64,{}",
                        base64::engine::general_purpose::STANDARD.encode(
                            std::fs::read(image).map_err(|_| "Could not read preview image.")?
                        )
                    ),
                });
            }
            Ok(previews)
        })();
        match result {
            Ok(p) => OpResult::ok(p),
            Err(e) => OpResult::err(e),
        }
    })
    .await
    .unwrap_or_else(|_| OpResult::err("Social preview failed."))
}
