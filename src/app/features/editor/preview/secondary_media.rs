use super::*;

pub(super) type AnnotationPreview = (String, String, u64, u64, u64, u64);

pub(super) fn annotation_preview(
    project: &ProjectManifest,
    asset_paths: &[EditorAssetPath],
    timeline_ticks: u64,
) -> Option<AnnotationPreview> {
    let annotation_preview = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Annotations && !track.muted)
        .and_then(|track| {
            let annotation_clip = track.clips.iter().find(|clip| {
                timeline_ticks >= clip.timeline_start_ticks
                    && timeline_ticks
                        < clip
                            .timeline_start_ticks
                            .saturating_add(clip.duration_ticks)
            })?;
            let asset = project.assets.iter().find(|asset| {
                asset.id == annotation_clip.asset_id && asset.kind == AssetKind::Annotations
            })?;
            let path = asset_paths
                .iter()
                .find(|path| path.asset_id == asset.id)?
                .path
                .as_str();
            Some((
                asset.id.clone(),
                editor_asset_source(path),
                annotation_clip.timeline_start_ticks,
                annotation_clip
                    .timeline_start_ticks
                    .saturating_add(annotation_clip.duration_ticks),
                annotation_clip.source_start_ticks,
                annotation_clip.source_duration_ticks(),
            ))
        });
    annotation_preview
}

pub(super) type CameraPreview = (String, f64, f64, f64, f64, String, String);

pub(super) fn camera_preview(
    project: &ProjectManifest,
    asset_paths: &[EditorAssetPath],
    timeline_ticks: u64,
    session: Signal<Option<EditorSessionInfo>>,
    preview_aspect_ratio: Signal<f64>,
) -> Option<CameraPreview> {
    let ticks_per_second = f64::from(project.timebase.ticks_per_second.max(1));
    let camera_clip = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Camera && !track.muted)
        .and_then(|track| {
            track
                .clips
                .iter()
                .find(|camera_clip| {
                    timeline_ticks >= camera_clip.timeline_start_ticks
                        && timeline_ticks
                            < camera_clip
                                .timeline_start_ticks
                                .saturating_add(camera_clip.duration_ticks)
                })
        });
    let camera_clip=if project.output_canvas.reels_enabled() {project.reels_camera_at(timeline_ticks)}else{camera_clip};
    let camera_preview = camera_clip.and_then(|camera_clip| {
            let camera_asset = project.assets.iter().find(|asset| {
                asset.id == camera_clip.asset_id && asset.kind == AssetKind::Video
            })?;
            let camera_path = asset_paths
                .iter()
                .find(|location| location.asset_id == camera_asset.id)
                .map(|location| location.path.as_str())?;
            let visual = camera_clip.visual;
            let mask_class = match visual.mask {
                VisualMask::None => "",
                VisualMask::Circle => " editor-preview-camera-circle",
            };
            let composition = visual.composition.unwrap_or_else(|| kelios_project::default_camera_composition(
                visual.mask, session.read().as_ref().and_then(|active| active.source_aspect_ratio).unwrap_or(preview_aspect_ratio())));
            let (composition_class, composition_style) = Some(composition)
                .map(|rect| {
                    (
                        " editor-preview-camera-composed",
                        format!(
                            "--camera-x: {:.3}%; --camera-y: {:.3}%; --camera-width: {:.3}%; --camera-height: {:.3}%;",
                            rect.x_milli as f64 / 10.0,
                            rect.y_milli as f64 / 10.0,
                            rect.width_milli as f64 / 10.0,
                            rect.height_milli as f64 / 10.0,
                        ),
                    )
                })
                .unwrap_or(("", String::new()));
            Some((
                editor_asset_source(camera_path),
                camera_clip.timeline_start_ticks as f64 / ticks_per_second,
                camera_clip
                    .timeline_start_ticks
                    .saturating_add(camera_clip.duration_ticks) as f64
                    / ticks_per_second,
                camera_clip.source_start_ticks as f64 / ticks_per_second,
                camera_clip.source_duration_ticks() as f64 / ticks_per_second,
                format!(
                    "{composition_style} clip-path: inset({:.2}% {:.2}% {:.2}% {:.2}%); opacity: {:.3}; transform: translate({:.2}%, {:.2}%) scale({:.3});",
                    visual.crop_top as f64 / 100.0,
                    visual.crop_right as f64 / 100.0,
                    visual.crop_bottom as f64 / 100.0,
                    visual.crop_left as f64 / 100.0,
                    visual.opacity_milli as f64 / 1_000.0,
                    visual.position_x_milli as f64 / 10.0,
                    visual.position_y_milli as f64 / 10.0,
                    visual.scale_milli as f64 / 1_000.0,
                ),
                format!("{mask_class}{composition_class}"),
            ))
        });
    camera_preview
}

pub(super) fn audio_previews(
    project: &ProjectManifest,
    asset_paths: &[EditorAssetPath],
) -> Vec<EditorPreviewAudio> {
    let ticks_per_second = f64::from(project.timebase.ticks_per_second.max(1));
    let mut audio_previews = Vec::new();
    for (track, audio_clip, audio_asset) in project.audio_clips() {
        let Some(audio_path) = asset_paths
            .iter()
            .find(|location| location.asset_id == audio_asset.id)
            .map(|location| location.path.as_str())
        else {
            continue;
        };
        audio_previews.push(EditorPreviewAudio {
            key: audio_clip.id.clone(),
            source: editor_asset_source(audio_path),
            timeline_start: audio_clip.timeline_start_ticks as f64 / ticks_per_second,
            timeline_end: audio_clip
                .timeline_start_ticks
                .saturating_add(audio_clip.duration_ticks) as f64
                / ticks_per_second,
            source_start: audio_clip.source_start_ticks as f64 / ticks_per_second,
            source_duration: audio_clip.source_duration_ticks() as f64 / ticks_per_second,
            volume: f64::from(audio_clip.audio.gain_milli) / 1_000.0,
            muted: track.muted || audio_clip.audio.muted,
            fade_in: audio_clip.audio.fade_in_ticks as f64 / ticks_per_second,
            fade_out: audio_clip.audio.fade_out_ticks as f64 / ticks_per_second,
        });
    }

    audio_previews
}
