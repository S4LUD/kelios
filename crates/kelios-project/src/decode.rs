use super::*;

#[derive(Debug)]
pub enum ProjectDecodeError {
    Json(serde_json::Error),
    UnsupportedLegacyVersion(u32),
    UnknownLegacyTrackKind(String),
    Validation(ProjectValidationError),
    TransitionMigration(ProjectEditError),
}

impl std::fmt::Display for ProjectDecodeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(error) => write!(formatter, "invalid project JSON: {error}"),
            Self::UnsupportedLegacyVersion(version) => {
                write!(formatter, "unsupported legacy project version {version}")
            }
            Self::UnknownLegacyTrackKind(kind) => {
                write!(formatter, "unknown legacy track kind `{kind}`")
            }
            Self::Validation(error) => error.fmt(formatter),
            Self::TransitionMigration(error) => write!(formatter,"could not upgrade transition timing: {error}"),
        }
    }
}

impl std::error::Error for ProjectDecodeError {}

impl From<serde_json::Error> for ProjectDecodeError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<ProjectValidationError> for ProjectDecodeError {
    fn from(error: ProjectValidationError) -> Self {
        Self::Validation(error)
    }
}

#[derive(Deserialize)]
struct LegacyProjectManifest {
    version: u32,
    duration_seconds: f64,
    fps: u32,
    tracks: Vec<LegacyProjectTrack>,
}

#[derive(Deserialize)]
struct LegacyProjectTrack {
    kind: String,
    file: String,
}

/// Decodes the current schema or upgrades earlier Kelios recording manifests
/// in memory. Migration never alters the source file.
pub fn decode_manifest(
    bytes: &[u8],
    legacy_project_id: impl Into<String>,
) -> Result<ProjectManifest, ProjectDecodeError> {
    let value: serde_json::Value = serde_json::from_slice(bytes)?;
    if value.get("schema_version").is_some() {
        let mut manifest: ProjectManifest = serde_json::from_value(value)?;
        let element_asset_ids = manifest
            .tracks
            .iter()
            .filter(|track| track.kind == TrackKind::Stickers)
            .flat_map(|track| track.clips.iter().map(|clip| clip.asset_id.as_str()))
            .collect::<std::collections::HashSet<_>>();
        for asset in &mut manifest.assets {
            let generated_shape = asset.kind == AssetKind::Image
                && asset
                    .relative_path
                    .rsplit('/')
                    .next()
                    .is_some_and(|name| name.starts_with("element-"));
            if generated_shape || element_asset_ids.contains(asset.id.as_str()) {
                asset.is_element = true;
            }
            if generated_shape {
                asset.generated = true;
            }
        }
        // Older versions use serde defaults for newer non-destructive
        // clip, track, and camera-mask controls. Marked legacy transition holds
        // additionally need the validated in-memory timing conversion below.
        let legacy_duration = matches!(manifest.schema_version, 2..=16);
        let legacy_transitions = matches!(manifest.schema_version, 2..=22);
        if matches!(manifest.schema_version, 2..=30) {
            manifest.schema_version = CURRENT_SCHEMA_VERSION;
        }
        if manifest.recording_source_asset_id.is_none() {
            manifest.recording_source_asset_id = manifest
                .tracks
                .iter()
                .find(|track| track.kind == TrackKind::Screen)
                .and_then(|track| track.clips.first())
                // Imported footage in recording-free projects has no capture
                // clock. Only the legacy recorder's stable asset owns one.
                .filter(|clip|clip.asset_id=="asset-screen")
                .map(|clip| clip.asset_id.clone());
        }
        if let Some(previous) = manifest.auto_zoom.as_ref()
            && previous.algorithm_version != AUTO_ZOOM_ALGORITHM_VERSION
        {
            // Version 1 baked the cursor into the recording. Later plans keep
            // pointer rendering separate, so retain their stored cursor mode.
            if previous.algorithm_version == 1 {
                manifest.baked_cursor = manifest.pointer_overlay;
            }
            manifest.auto_zoom = AutoZoomPlan::generate(
                previous.settings,
                &manifest.interactions,
                manifest.duration_ticks,
            );
        }
        if legacy_duration { manifest.repair_legacy_recording_duration(); }
        manifest.validate()?;
        // Upgrade sampled/repeated-dead-zone plans from original metadata,
        // keeping their mode and all unrelated timeline/background settings.
        if let Some(settings)=manifest.canvas_follow.as_ref().filter(|plan|plan.version<canvas_follow::ALGORITHM_VERSION).map(|plan|plan.settings)
            && manifest.canvas_follow_supported(settings.mode) {
            manifest.refresh_canvas_follow().map_err(|_|ProjectDecodeError::Validation(ProjectValidationError::InvalidOutputCanvas))?;
            manifest.validate()?;
        }
        if legacy_transitions {
            manifest.upgrade_held_transitions().map_err(ProjectDecodeError::TransitionMigration)?;
        }
        return Ok(manifest);
    }

    let legacy: LegacyProjectManifest = serde_json::from_value(value)?;
    if legacy.version != 1 {
        return Err(ProjectDecodeError::UnsupportedLegacyVersion(legacy.version));
    }
    let mut manifest = ProjectManifest::new(legacy_project_id, legacy.duration_seconds, legacy.fps);
    for track in legacy.tracks {
        let kind = match track.kind.as_str() {
            "screen" => TrackKind::Screen,
            "camera" => TrackKind::Camera,
            "microphone" => TrackKind::Microphone,
            "system_audio" => TrackKind::SystemAudio,
            other => return Err(ProjectDecodeError::UnknownLegacyTrackKind(other.to_owned())),
        };
        manifest.add_recording_track(kind, track.file);
    }
    manifest.validate()?;
    Ok(manifest)
}

pub fn seconds_to_ticks(seconds: f64) -> u64 {
    if !seconds.is_finite() || seconds <= 0.0 {
        return 0;
    }
    (seconds * TIMELINE_TICKS_PER_SECOND as f64)
        .round()
        .clamp(0.0, u64::MAX as f64) as u64
}
