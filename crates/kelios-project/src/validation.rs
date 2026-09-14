use super::*;

impl ProjectManifest {
    pub fn validate(&self) -> Result<(), ProjectValidationError> {
        if self.schema_version != CURRENT_SCHEMA_VERSION {
            return Err(ProjectValidationError::UnsupportedSchemaVersion(
                self.schema_version,
            ));
        }
        if self.project_id.trim().is_empty() {
            return Err(ProjectValidationError::EmptyProjectId);
        }
        if self.timebase.ticks_per_second == 0 {
            return Err(ProjectValidationError::InvalidTimebase);
        }
        if self.frame_rate.numerator == 0 || self.frame_rate.denominator == 0 {
            return Err(ProjectValidationError::InvalidFrameRate);
        }

        let mut asset_ids = HashSet::new();
        for asset in &self.assets {
            if asset.id.is_empty() || !asset_ids.insert(asset.id.as_str()) {
                return Err(ProjectValidationError::DuplicateOrEmptyAssetId(
                    asset.id.clone(),
                ));
            }
            if !is_portable_relative_path(&asset.relative_path) {
                return Err(ProjectValidationError::UnsafeAssetPath(
                    asset.relative_path.clone(),
                ));
            }
            if let Some(waveform) = &asset.waveform {
                if asset.kind != AssetKind::Audio
                    || waveform.points_per_second == 0
                    || waveform.peaks.len() > MAX_WAVEFORM_POINTS
                {
                    return Err(ProjectValidationError::InvalidWaveform(asset.id.clone()));
                }
            }
        }

        let mut track_ids = HashSet::new();
        let mut clip_ids = HashSet::new();
        for track in &self.tracks {
            if track.id.is_empty() || !track_ids.insert(track.id.as_str()) {
                return Err(ProjectValidationError::DuplicateOrEmptyTrackId(
                    track.id.clone(),
                ));
            }
            for clip in &track.clips {
                if clip.id.is_empty() || !clip_ids.insert(clip.id.as_str()) {
                    return Err(ProjectValidationError::DuplicateOrEmptyClipId(
                        clip.id.clone(),
                    ));
                }
                if clip.duration_ticks == 0 {
                    return Err(ProjectValidationError::EmptyClip(clip.id.clone()));
                }
                if !asset_ids.contains(clip.asset_id.as_str()) {
                    return Err(ProjectValidationError::MissingAsset {
                        clip_id: clip.id.clone(),
                        asset_id: clip.asset_id.clone(),
                    });
                }
                let Some(timeline_end) = clip.timeline_start_ticks.checked_add(clip.duration_ticks)
                else {
                    return Err(ProjectValidationError::ClipTimeOverflow(clip.id.clone()));
                };
                if timeline_end > self.duration_ticks {
                    return Err(ProjectValidationError::ClipOutsideTimeline(clip.id.clone()));
                }
                let Some(asset) = self.assets.iter().find(|asset| asset.id == clip.asset_id) else {
                    return Err(ProjectValidationError::MissingAsset {
                        clip_id: clip.id.clone(),
                        asset_id: clip.asset_id.clone(),
                    });
                };
                if asset.kind != track.kind.asset_kind() {
                    return Err(ProjectValidationError::TrackAssetKindMismatch {
                        track_id: track.id.clone(),
                        asset_id: asset.id.clone(),
                    });
                }
                let Some(source_end) = clip.source_start_ticks.checked_add(clip.duration_ticks)
                else {
                    return Err(ProjectValidationError::ClipTimeOverflow(clip.id.clone()));
                };
                if source_end > asset.duration_ticks {
                    return Err(ProjectValidationError::ClipOutsideAsset(clip.id.clone()));
                }
                let visual = clip.visual;
                if u32::from(visual.crop_left) + u32::from(visual.crop_right) >= 10_000
                    || u32::from(visual.crop_top) + u32::from(visual.crop_bottom) >= 10_000
                    || !(-100_000..=100_000).contains(&visual.position_x_milli)
                    || !(-100_000..=100_000).contains(&visual.position_y_milli)
                    || !(100..=10_000).contains(&visual.scale_milli)
                    || visual.opacity_milli > 1_000
                {
                    return Err(ProjectValidationError::InvalidVisualAdjustment(
                        clip.id.clone(),
                    ));
                }
                if visual.composition.is_some_and(|rect| {
                    rect.width_milli == 0
                        || rect.height_milli == 0
                        || u32::from(rect.x_milli) + u32::from(rect.width_milli) > 1_000
                        || u32::from(rect.y_milli) + u32::from(rect.height_milli) > 1_000
                }) {
                    return Err(ProjectValidationError::InvalidVisualAdjustment(
                        clip.id.clone(),
                    ));
                }
                if clip.audio.gain_milli > 4_000 {
                    return Err(ProjectValidationError::InvalidAudioAdjustment(
                        clip.id.clone(),
                    ));
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectValidationError {
    UnsupportedSchemaVersion(u32),
    EmptyProjectId,
    InvalidTimebase,
    InvalidFrameRate,
    DuplicateOrEmptyAssetId(String),
    DuplicateOrEmptyTrackId(String),
    DuplicateOrEmptyClipId(String),
    EmptyClip(String),
    UnsafeAssetPath(String),
    InvalidWaveform(String),
    MissingAsset { clip_id: String, asset_id: String },
    TrackAssetKindMismatch { track_id: String, asset_id: String },
    ClipTimeOverflow(String),
    ClipOutsideTimeline(String),
    ClipOutsideAsset(String),
    InvalidVisualAdjustment(String),
    InvalidAudioAdjustment(String),
}

impl std::fmt::Display for ProjectValidationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedSchemaVersion(version) => {
                write!(formatter, "unsupported project schema version {version}")
            }
            Self::EmptyProjectId => formatter.write_str("project ID is empty"),
            Self::InvalidTimebase => formatter.write_str("timeline timebase must be non-zero"),
            Self::InvalidFrameRate => formatter.write_str("frame rate must be non-zero"),
            Self::DuplicateOrEmptyAssetId(id) => write!(formatter, "invalid asset ID `{id}`"),
            Self::DuplicateOrEmptyTrackId(id) => write!(formatter, "invalid track ID `{id}`"),
            Self::DuplicateOrEmptyClipId(id) => write!(formatter, "invalid clip ID `{id}`"),
            Self::EmptyClip(id) => write!(formatter, "clip `{id}` has no duration"),
            Self::UnsafeAssetPath(path) => write!(formatter, "unsafe asset path `{path}`"),
            Self::InvalidWaveform(id) => write!(formatter, "invalid waveform for asset `{id}`"),
            Self::MissingAsset { clip_id, asset_id } => {
                write!(
                    formatter,
                    "clip `{clip_id}` references missing asset `{asset_id}`"
                )
            }
            Self::TrackAssetKindMismatch { track_id, asset_id } => write!(
                formatter,
                "track `{track_id}` cannot contain asset `{asset_id}` of that media type"
            ),
            Self::ClipTimeOverflow(id) => write!(formatter, "clip `{id}` time range overflows"),
            Self::ClipOutsideTimeline(id) => {
                write!(formatter, "clip `{id}` extends beyond the project timeline")
            }
            Self::ClipOutsideAsset(id) => {
                write!(formatter, "clip `{id}` extends beyond its source asset")
            }
            Self::InvalidVisualAdjustment(id) => {
                write!(formatter, "clip `{id}` has invalid visual adjustments")
            }
            Self::InvalidAudioAdjustment(id) => {
                write!(formatter, "clip `{id}` has invalid audio adjustments")
            }
        }
    }
}

impl std::error::Error for ProjectValidationError {}

fn is_portable_relative_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.starts_with('\\') {
        return false;
    }
    if path.len() >= 2 && path.as_bytes()[1] == b':' {
        return false;
    }
    !path
        .split(['/', '\\'])
        .any(|component| component.is_empty() || component == "." || component == "..")
}
