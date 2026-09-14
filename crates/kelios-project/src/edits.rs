use super::*;

impl ProjectManifest {
    /// Applies one non-destructive edit transactionally. The manifest is only
    /// replaced after the complete result passes project validation.
    pub fn apply_edit(&mut self, operation: EditOperation) -> Result<(), ProjectEditError> {
        let mut edited = self.clone();
        edited.apply_edit_unchecked(operation)?;
        edited.validate().map_err(ProjectEditError::InvalidResult)?;
        *self = edited;
        Ok(())
    }

    fn apply_edit_unchecked(&mut self, operation: EditOperation) -> Result<(), ProjectEditError> {
        match operation {
            EditOperation::TrimStart {
                clip_id,
                delta_ticks,
            } => {
                let clip = self.clip_mut(&clip_id)?;
                clip.timeline_start_ticks = add_signed(clip.timeline_start_ticks, delta_ticks)?;
                clip.source_start_ticks = add_signed(clip.source_start_ticks, delta_ticks)?;
                clip.duration_ticks = subtract_signed(clip.duration_ticks, delta_ticks)?;
            }
            EditOperation::TrimEnd {
                clip_id,
                delta_ticks,
            } => {
                let clip = self.clip_mut(&clip_id)?;
                clip.duration_ticks = subtract_signed(clip.duration_ticks, delta_ticks)?;
            }
            EditOperation::Move {
                clip_id,
                delta_ticks,
            } => {
                let (track_index, clip_index) = self.clip_position(&clip_id)?;
                let original_start =
                    self.tracks[track_index].clips[clip_index].timeline_start_ticks;
                let target_start = add_signed(original_start, delta_ticks)?;
                let asset_id = self.tracks[track_index].clips[clip_index].asset_id.clone();
                let ripple = self
                    .assets
                    .iter()
                    .find(|asset| asset.id == asset_id)
                    .is_some_and(|asset| matches!(asset.kind, AssetKind::Video | AssetKind::Image));
                if ripple {
                    let moved = self.tracks[track_index].clips.remove(clip_index);
                    self.tracks[track_index]
                        .clips
                        .sort_by_key(|clip| clip.timeline_start_ticks);
                    let insert_at = self.tracks[track_index]
                        .clips
                        .iter()
                        .position(|clip| {
                            target_start
                                < clip
                                    .timeline_start_ticks
                                    .saturating_add(clip.duration_ticks / 2)
                        })
                        .unwrap_or(self.tracks[track_index].clips.len());
                    self.tracks[track_index].clips.insert(insert_at, moved);
                    pack_track_clips(&mut self.tracks[track_index].clips)?;
                } else {
                    self.tracks[track_index].clips[clip_index].timeline_start_ticks = target_start;
                }
            }
            EditOperation::DeleteClip { clip_id } => {
                let (track_index, clip_index) = self.clip_position(&clip_id)?;
                let asset_id = self.tracks[track_index].clips[clip_index].asset_id.clone();
                let ripple = self
                    .assets
                    .iter()
                    .find(|asset| asset.id == asset_id)
                    .is_some_and(|asset| matches!(asset.kind, AssetKind::Video | AssetKind::Image));
                self.tracks[track_index].clips.remove(clip_index);
                if ripple {
                    pack_track_clips(&mut self.tracks[track_index].clips)?;
                }
            }
            EditOperation::Split {
                clip_id,
                timeline_ticks,
            } => {
                let (track_index, clip_index) = self.clip_position(&clip_id)?;
                let original = self.tracks[track_index].clips[clip_index].clone();
                let end = original
                    .timeline_start_ticks
                    .checked_add(original.duration_ticks)
                    .ok_or(ProjectEditError::ArithmeticOverflow)?;
                if timeline_ticks <= original.timeline_start_ticks || timeline_ticks >= end {
                    return Err(ProjectEditError::SplitOutsideClip);
                }
                let left_duration = timeline_ticks - original.timeline_start_ticks;
                let right_duration = original.duration_ticks - left_duration;
                let mut right = original.clone();
                right.id = self.unique_split_id(&original.id);
                right.timeline_start_ticks = timeline_ticks;
                right.source_start_ticks = original
                    .source_start_ticks
                    .checked_add(left_duration)
                    .ok_or(ProjectEditError::ArithmeticOverflow)?;
                right.duration_ticks = right_duration;
                self.tracks[track_index].clips[clip_index].duration_ticks = left_duration;
                self.tracks[track_index].clips.insert(clip_index + 1, right);
            }
            EditOperation::StitchTrack { track_id } => {
                let track = self
                    .tracks
                    .iter_mut()
                    .find(|track| track.id == track_id)
                    .ok_or(ProjectEditError::TrackNotFound)?;
                track.clips.sort_by_key(|clip| clip.timeline_start_ticks);
                pack_track_clips(&mut track.clips)?;
            }
            EditOperation::SetCrop {
                clip_id,
                left,
                top,
                right,
                bottom,
            } => {
                if !matches!(
                    self.clip_asset_kind(&clip_id)?,
                    AssetKind::Video | AssetKind::Image
                ) {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let visual = &mut self.clip_mut(&clip_id)?.visual;
                visual.crop_left = left;
                visual.crop_top = top;
                visual.crop_right = right;
                visual.crop_bottom = bottom;
            }
            EditOperation::SetVisual {
                clip_id,
                position_x_milli,
                position_y_milli,
                scale_milli,
                opacity_milli,
            } => {
                if !matches!(
                    self.clip_asset_kind(&clip_id)?,
                    AssetKind::Video | AssetKind::Image
                ) {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let visual = &mut self.clip_mut(&clip_id)?.visual;
                visual.position_x_milli = position_x_milli;
                visual.position_y_milli = position_y_milli;
                visual.scale_milli = scale_milli;
                visual.opacity_milli = opacity_milli;
            }
            EditOperation::SetAudio {
                clip_id,
                gain_milli,
                muted,
            } => {
                if self.clip_asset_kind(&clip_id)? != AssetKind::Audio {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let audio = &mut self.clip_mut(&clip_id)?.audio;
                audio.gain_milli = gain_milli;
                audio.muted = muted;
            }
            EditOperation::SetTrackMuted { track_id, muted } => {
                let track = self
                    .tracks
                    .iter_mut()
                    .find(|track| track.id == track_id)
                    .ok_or(ProjectEditError::TrackNotFound)?;
                if !matches!(
                    track.kind,
                    TrackKind::Microphone
                        | TrackKind::SystemAudio
                        | TrackKind::SoundEffects
                        | TrackKind::GeneratedVoice
                ) {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                track.muted = muted;
            }
        }
        Ok(())
    }

    fn clip_position(&self, clip_id: &str) -> Result<(usize, usize), ProjectEditError> {
        self.tracks
            .iter()
            .enumerate()
            .find_map(|(track_index, track)| {
                track
                    .clips
                    .iter()
                    .position(|clip| clip.id == clip_id)
                    .map(|clip_index| (track_index, clip_index))
            })
            .ok_or(ProjectEditError::ClipNotFound)
    }

    fn clip_mut(&mut self, clip_id: &str) -> Result<&mut TimelineClip, ProjectEditError> {
        let (track_index, clip_index) = self.clip_position(clip_id)?;
        Ok(&mut self.tracks[track_index].clips[clip_index])
    }

    fn clip_asset_kind(&self, clip_id: &str) -> Result<AssetKind, ProjectEditError> {
        let (track_index, clip_index) = self.clip_position(clip_id)?;
        let asset_id = &self.tracks[track_index].clips[clip_index].asset_id;
        self.assets
            .iter()
            .find(|asset| asset.id == *asset_id)
            .map(|asset| asset.kind)
            .ok_or(ProjectEditError::ClipNotFound)
    }

    fn unique_split_id(&self, source_id: &str) -> String {
        (1u64..)
            .map(|sequence| format!("{source_id}-split-{sequence}"))
            .find(|candidate| {
                self.tracks
                    .iter()
                    .flat_map(|track| &track.clips)
                    .all(|clip| clip.id != *candidate)
            })
            .expect("finite project cannot exhaust split IDs")
    }
}

fn pack_track_clips(clips: &mut [TimelineClip]) -> Result<(), ProjectEditError> {
    let mut cursor = 0u64;
    for clip in clips {
        clip.timeline_start_ticks = cursor;
        cursor = cursor
            .checked_add(clip.duration_ticks)
            .ok_or(ProjectEditError::ArithmeticOverflow)?;
    }
    Ok(())
}

fn add_signed(value: u64, delta: i64) -> Result<u64, ProjectEditError> {
    if delta >= 0 {
        value
            .checked_add(delta as u64)
            .ok_or(ProjectEditError::ArithmeticOverflow)
    } else {
        value
            .checked_sub(delta.unsigned_abs())
            .ok_or(ProjectEditError::EditOutsideBounds)
    }
}

fn subtract_signed(value: u64, delta: i64) -> Result<u64, ProjectEditError> {
    if delta >= 0 {
        value
            .checked_sub(delta as u64)
            .ok_or(ProjectEditError::EditOutsideBounds)
    } else {
        value
            .checked_add(delta.unsigned_abs())
            .ok_or(ProjectEditError::ArithmeticOverflow)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectEditError {
    ClipNotFound,
    TrackNotFound,
    SplitOutsideClip,
    EditOutsideBounds,
    ArithmeticOverflow,
    AdjustmentNotSupported,
    InvalidResult(ProjectValidationError),
}

impl std::fmt::Display for ProjectEditError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ClipNotFound => formatter.write_str("selected clip no longer exists"),
            Self::TrackNotFound => formatter.write_str("selected track no longer exists"),
            Self::SplitOutsideClip => formatter
                .write_str("move the playhead between the clip start and end before splitting"),
            Self::EditOutsideBounds => formatter.write_str("edit would move outside the source"),
            Self::ArithmeticOverflow => formatter.write_str("edit timing is too large"),
            Self::AdjustmentNotSupported => {
                formatter.write_str("that adjustment is not supported by this clip type")
            }
            Self::InvalidResult(error) => write!(formatter, "edit is not valid: {error}"),
        }
    }
}

impl std::error::Error for ProjectEditError {}
