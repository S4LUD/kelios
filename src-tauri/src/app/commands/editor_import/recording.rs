use super::*;

/// Owns only a newly created, UUID-named import directory. Failed preparation
/// or persistence removes these copies; it never removes a source recording.
pub(super) struct RecordingImportFiles {
    pub(super) directory: std::path::PathBuf,
    pub(super) keep: bool,
}
struct CheckedRecordingSource {
    asset: ProjectAsset,
    kind: TrackKind,
    visual: kelios_project::VisualAdjustment,
    path: std::path::PathBuf,
    probe: kelios_encode::MediaProbe,
    duration: u64,
    fingerprint: (u64, u128),
}
impl Drop for RecordingImportFiles {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }
}

pub(super) fn stage_kelios_recording_import(
    output_path: &std::path::Path,
    project: &ProjectManifest,
    source: &std::path::Path,
) -> Result<(ProjectManifest, RecordingImportFiles), String> {
    use std::io::Read;
    let source = source
        .canonicalize()
        .map_err(|e| format!("Recording folder is unavailable: {e}"))?;
    let root = editor_asset_root(output_path)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if source == root {
        return Err("Choose another recording, not the project you are editing.".into());
    }
    protect_active_recording_path(&source)?;
    let manifest_path = source.join("project.json").canonicalize().map_err(|_| {
        "Choose a finalized Kelios recording folder containing project.json.".to_owned()
    })?;
    if !manifest_path.starts_with(&source) {
        return Err("Recording metadata points outside its folder.".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&manifest_path)
        .map_err(|_| {
            "Choose a finalized Kelios recording folder containing project.json.".to_owned()
        })?
        .take(kelios_project::MAX_PROJECT_MANIFEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > kelios_project::MAX_PROJECT_MANIFEST_BYTES {
        return Err("Recording metadata is too large.".into());
    }
    let recorded = kelios_project::decode_manifest(&bytes, "recording-import")
        .map_err(|e| format!("Could not read recording: {e}"))?;
    if recorded.timebase.ticks_per_second != kelios_project::TIMELINE_TICKS_PER_SECOND
        || project.timebase.ticks_per_second != kelios_project::TIMELINE_TICKS_PER_SECOND
    {
        return Err("This recording uses an unsupported time format.".into());
    }
    let screen = recorded
        .canvas_reference_asset()
        .filter(|asset| asset.kind == AssetKind::Video)
        .ok_or("This folder has no original recording video.")?;
    let label = source
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Kelios recording")
        .to_owned();
    let mut sources = vec![(
        screen.clone(),
        TrackKind::Screen,
        kelios_project::VisualAdjustment::default(),
    )];
    for kind in [
        TrackKind::Microphone,
        TrackKind::SystemAudio,
        TrackKind::Camera,
    ] {
        let clip = recorded
            .tracks
            .iter()
            .filter(|track| track.kind == kind)
            .find_map(|track| track.clips.first());
        let stable_id = format!("asset-{}", kind.stable_name());
        let Some(stored) = recorded
            .assets
            .iter()
            .find(|asset| asset.id == stable_id)
            .or_else(|| {
                clip.and_then(|clip| {
                    recorded
                        .assets
                        .iter()
                        .find(|asset| asset.id == clip.asset_id)
                })
            })
        else {
            continue;
        };
        let asset = if kind == TrackKind::Camera {
            stored
        } else {
            recorded.original_audio_asset(&stored.id)?
        };
        let mut visual =
            clip.map(|clip| clip.visual)
                .unwrap_or_else(|| kelios_project::VisualAdjustment {
                    mask: kelios_project::VisualMask::Circle,
                    ..Default::default()
                });
        if kind == TrackKind::Camera {
            // Keep the recorded camera placement as an independent media layer.
            // Source-clock editor cuts/effects in the other project are not merged.
            visual.entrance_animation = kelios_project::ElementAnimation::None;
            visual.exit_animation = kelios_project::ElementAnimation::None;
        }
        sources.push((asset.clone(), kind, visual));
    }
    // Validate every source before copying. Canonical containment also rejects
    // symlink/junction escapes from a user-selected recording directory.
    let mut checked = Vec::new();
    let mut total = 0u64;
    for (asset, kind, visual) in sources {
        let path = source
            .join(&asset.relative_path)
            .canonicalize()
            .map_err(|e| format!("Recording media is missing: {e}"))?;
        if !path.starts_with(&source) {
            return Err("Recording media points outside its folder.".into());
        }
        protect_active_recording_path(&path)?;
        let fingerprint = source_fingerprint(&path)?;
        let metadata = path.metadata().map_err(|e| e.to_string())?;
        total = total
            .checked_add(metadata.len())
            .ok_or("Recording is too large.")?;
        if !metadata.is_file() || total > 20 * 1024 * 1024 * 1024 {
            return Err("Recording exceeds the 20 GB import limit.".into());
        }
        let probe = kelios_encode::probe_media(&path)
            .map_err(|e| format!("Could not read recording media: {e:#}"))?;
        if (kind == TrackKind::Screen || kind == TrackKind::Camera)
            && (probe.width.is_none() || probe.height.is_none())
            || matches!(kind, TrackKind::Microphone | TrackKind::SystemAudio) && !probe.has_audio
        {
            return Err("A recording track has no usable media stream.".into());
        }
        let duration = kelios_project::seconds_to_ticks(probe.duration_s);
        if duration == 0 {
            return Err("A recording track has no usable duration.".into());
        }
        checked.push(CheckedRecordingSource {
            asset,
            kind,
            visual,
            path,
            probe,
            duration,
            fingerprint,
        });
    }
    let import_root = editor_import_directory(output_path);
    let parent = import_root
        .ancestors()
        .find(|path| path.exists())
        .ok_or("Project media folder is unavailable.")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !parent.starts_with(&root) {
        return Err("Recording import folder points outside the project.".into());
    }
    std::fs::create_dir_all(&import_root).map_err(|e| e.to_string())?;
    if !import_root
        .canonicalize()
        .map_err(|e| e.to_string())?
        .starts_with(&root)
    {
        return Err("Recording import folder points outside the project.".into());
    }
    let id = uuid::Uuid::new_v4().simple().to_string();
    let directory = import_root.join(format!("recording-{id}"));
    std::fs::create_dir(&directory).map_err(|e| e.to_string())?;
    let staged = RecordingImportFiles {
        directory: directory.clone(),
        keep: false,
    };
    let directory = directory.canonicalize().map_err(|e| e.to_string())?;
    if !directory.starts_with(&root) {
        return Err("Recording import escaped the project folder.".into());
    }
    let mut edited = project.clone();
    let start = edited
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Screen)
        .flat_map(|track| &track.clips)
        .map(|clip| {
            clip.timeline_start_ticks
                .saturating_add(clip.duration_ticks)
        })
        .max()
        .unwrap_or(0);
    let has_sidecar_audio = checked
        .iter()
        .any(|source| matches!(source.kind, TrackKind::Microphone | TrackKind::SystemAudio));
    let screen_probe = &checked
        .first()
        .ok_or("The recording has no video source.")?
        .probe;
    let source_aspect = f64::from(screen_probe.width.unwrap_or(16))
        / f64::from(screen_probe.height.unwrap_or(9).max(1));
    for (
        index,
        CheckedRecordingSource {
            asset,
            kind,
            mut visual,
            path,
            probe,
            duration,
            fingerprint,
        },
    ) in checked.into_iter().enumerate()
    {
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("media");
        let destination = directory.join(format!("{}.{extension}", kind.stable_name()));
        std::fs::copy(&path, &destination)
            .map_err(|e| format!("Could not copy recording media: {e}"))?;
        if source_fingerprint(&path)? != fingerprint
            || destination.metadata().map_err(|e| e.to_string())?.len() != fingerprint.0
        {
            return Err("Recording media changed during import. Try again when it is no longer being modified.".into());
        }
        let relative = destination
            .strip_prefix(&root)
            .map_err(|_| "Invalid import folder.")?
            .to_string_lossy()
            .replace('\\', "/");
        let asset_id = format!("recording-{id}-{index}");
        let audio = matches!(kind, TrackKind::Microphone | TrackKind::SystemAudio);
        edited.assets.push(ProjectAsset {
            id: asset_id.clone(),
            kind: if audio {
                AssetKind::Audio
            } else {
                AssetKind::Video
            },
            display_name: Some(if kind == TrackKind::Screen {
                label.clone()
            } else {
                format!("{label} · {}", kind.display_name())
            }),
            is_element: false,
            generated: false,
            relative_path: relative.clone(),
            duration_ticks: duration,
            waveform: if audio {
                kelios_encode::summarize_media_audio(&destination).unwrap_or(None)
            } else {
                None
            },
        });
        if kind == TrackKind::Screen {
            edited
                .apply_edit(EditOperation::AppendAssetToVideoTrack {
                    asset_id: asset_id.clone(),
                })
                .map_err(|e| e.to_string())?;
            if probe.has_audio {
                edited.register_imported_video_audio(&asset_id, None);
                let clip = edited
                    .tracks
                    .iter_mut()
                    .filter(|track| track.kind == TrackKind::Screen)
                    .flat_map(|track| &mut track.clips)
                    .find(|clip| clip.asset_id == asset_id)
                    .ok_or("Imported video clip is unavailable.")?;
                clip.audio.muted = true;
                if !has_sidecar_audio {
                    let mut embedded = asset.clone();
                    embedded.id = format!("{asset_id}-separate-audio");
                    embedded.kind = AssetKind::Audio;
                    embedded.relative_path = relative;
                    embedded.display_name = Some(format!("{label} · Audio"));
                    embedded.generated = false;
                    embedded.is_element = false;
                    embedded.duration_ticks = duration;
                    let embedded_id = embedded.id.clone();
                    edited.assets.push(embedded);
                    edited
                        .apply_edit(EditOperation::AddAssetToTimeline {
                            asset_id: embedded_id,
                            timeline_start_ticks: start,
                            as_element: false,
                        })
                        .map_err(|e| e.to_string())?;
                }
            }
        } else {
            if kind == TrackKind::Camera {
                visual.composition = Some(visual.composition.unwrap_or_else(|| {
                    kelios_project::default_camera_composition(visual.mask, source_aspect)
                }));
            }
            let timeline_duration=edited.duration_at_track_speed(duration).map_err(|error|error.to_string())?;
            let speed_milli=edited.whole_track_speed_milli();
            edited.duration_ticks = edited.duration_ticks.max(
                start
                    .checked_add(timeline_duration)
                    .ok_or("Recording timing is too large.")?,
            );
            edited.tracks.push(kelios_project::ProjectTrack {
                id: format!("track-recording-{id}-{index}"),
                kind: if audio {
                    TrackKind::Audio
                } else {
                    TrackKind::Media
                },
                name: format!("{label} · {}", kind.display_name()),
                muted: false,
                clips: vec![kelios_project::TimelineClip {
                    id: format!("clip-recording-{id}-{index}"),
                    asset_id,
                    timeline_start_ticks: start,
                    source_start_ticks: 0,
                    duration_ticks: timeline_duration,
                    source_duration_ticks: Some(duration),
                    speed_milli,
                    visual,
                    audio: kelios_project::AudioAdjustment {
                        muted: !audio,
                        ..Default::default()
                    },
                    transition_out: None,
                }],
            });
        }
    }
    edited
        .validate()
        .map_err(|e| format!("Imported recording is invalid: {e}"))?;
    Ok((edited, staged))
}
