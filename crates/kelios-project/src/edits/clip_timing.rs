use super::*;

impl ProjectManifest {
    /// Called only by the exhaustive internal edit dispatcher.
    pub(super) fn apply_clip_timing_edit(
        &mut self,
        operation: EditOperation,
    ) -> Result<(), ProjectEditError> {
        self.apply_clip_timing_edit_with_ripple(operation, true)
    }

    pub(crate) fn apply_clip_timing_edit_with_ripple(
        &mut self, operation: EditOperation, ripple: bool,
    ) -> Result<(), ProjectEditError> {
        match operation {
            EditOperation::TrimStart {
                clip_id,
                delta_ticks,
            } => {
                let is_static_image = self.clip_asset_kind(&clip_id)? == AssetKind::Image;
                let clip = self.clip_mut(&clip_id)?;
                let source_removed = if delta_ticks >= 0 {
                    clip.source_offset_at(delta_ticks as u64)
                } else {
                    // Extending before a retimed clip requires additional source
                    // outside the saved span; keep that operation at 1× only.
                    if clip.speed_milli != 1_000 {
                        return Err(ProjectEditError::SpeedNotSupported);
                    }
                    delta_ticks.unsigned_abs()
                };
                clip.timeline_start_ticks = add_signed(clip.timeline_start_ticks, delta_ticks)?;
                if !is_static_image {
                    clip.source_start_ticks = add_signed(
                        clip.source_start_ticks,
                        if delta_ticks >= 0 {
                            i64::try_from(source_removed)
                                .map_err(|_| ProjectEditError::ArithmeticOverflow)?
                        } else {
                            -i64::try_from(source_removed)
                                .map_err(|_| ProjectEditError::ArithmeticOverflow)?
                        },
                    )?;
                }
                clip.source_duration_ticks = Some(if delta_ticks >= 0 {
                    clip.source_duration_ticks().saturating_sub(source_removed)
                } else {
                    clip.source_duration_ticks().saturating_add(source_removed)
                });
                clip.duration_ticks = subtract_signed(clip.duration_ticks, delta_ticks)?;
            }
            EditOperation::TrimEnd {
                clip_id,
                delta_ticks,
            } => {
                let (track_index, _) = self.clip_position(&clip_id)?;
                let static_image=self.clip_asset_kind(&clip_id)? == AssetKind::Image;
                let ripple_image = ripple && self.tracks[track_index].kind == TrackKind::Screen
                    && (static_image || self.clips_are_linked(&[clip_id.clone()]));
                let clip = self.clip_mut(&clip_id)?;
                let old_end = clip.timeline_start_ticks.saturating_add(clip.duration_ticks);
                if delta_ticks < 0 && clip.speed_milli != 1_000 && !static_image {
                    return Err(ProjectEditError::SpeedNotSupported);
                }
                let source_removed = if delta_ticks >= 0 {
                    clip.source_duration_ticks().saturating_sub(
                        clip.source_offset_at(
                            clip.duration_ticks.saturating_sub(delta_ticks as u64),
                        ),
                    )
                } else {
                    if static_image {
                        u64::try_from(u128::from(delta_ticks.unsigned_abs())*u128::from(clip.source_duration_ticks())/u128::from(clip.duration_ticks))
                            .map_err(|_|ProjectEditError::ArithmeticOverflow)?
                    }else{delta_ticks.unsigned_abs()}
                };
                clip.source_duration_ticks = Some(if delta_ticks >= 0 {
                    clip.source_duration_ticks().saturating_sub(source_removed)
                } else {
                    clip.source_duration_ticks().saturating_add(source_removed)
                });
                clip.duration_ticks = subtract_signed(clip.duration_ticks, delta_ticks)?;
                if ripple_image {
                    // Preserve existing gaps while moving later footage by the
                    // actual resize delta. Linked companions follow below.
                    for later in &mut self.tracks[track_index].clips {
                        if later.id != clip_id && later.timeline_start_ticks >= old_end {
                            later.timeline_start_ticks = subtract_signed(later.timeline_start_ticks, delta_ticks)?;
                        }
                    }
                }
            }
            EditOperation::Move {
                clip_id,
                delta_ticks,
            } => {
                let (track_index, clip_index) = self.clip_position(&clip_id)?;
                let original_start =
                    self.tracks[track_index].clips[clip_index].timeline_start_ticks;
                let target_start = add_signed(original_start, delta_ticks)?;
                let target_end = target_start.checked_add(self.tracks[track_index].clips[clip_index].duration_ticks)
                    .ok_or(ProjectEditError::ArithmeticOverflow)?;
                let reorder = self.tracks[track_index].kind == TrackKind::Screen
                    && self.tracks[track_index].clips.iter().any(|other|other.id != clip_id
                        && target_start < other.timeline_start_ticks.saturating_add(other.duration_ticks)
                        && other.timeline_start_ticks < target_end);
                if reorder {
                    let moved = self.tracks[track_index].clips.remove(clip_index);
                    self.tracks[track_index].clips.sort_by_key(|clip|clip.timeline_start_ticks);
                    let index = self.tracks[track_index].clips.iter().position(|clip|
                        target_start < clip.timeline_start_ticks.saturating_add(clip.duration_ticks / 2))
                        .unwrap_or(self.tracks[track_index].clips.len());
                    self.tracks[track_index].clips.insert(index, moved);
                    pack_track_clips(&mut self.tracks[track_index].clips)?;
                } else {
                    self.tracks[track_index].clips[clip_index].timeline_start_ticks = target_start;
                    self.tracks[track_index].clips.sort_by_key(|clip| clip.timeline_start_ticks);
                }
            }
            EditOperation::DuplicateVideo { clip_id } => {
                let (track, index) = self.clip_position(&clip_id)?;
                if self.tracks[track].kind != TrackKind::Screen
                    || !matches!(
                        self.clip_asset_kind(&clip_id)?,
                        AssetKind::Video | AssetKind::Image
                    )
                {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let mut copy = self.tracks[track].clips[index].clone();
                copy.id = self.unique_clip_id(&format!("{}-copy", copy.id));
                copy.timeline_start_ticks = copy
                    .timeline_start_ticks
                    .checked_add(copy.duration_ticks)
                    .ok_or(ProjectEditError::ArithmeticOverflow)?;
                for later in &mut self.tracks[track].clips[index + 1..] {
                    later.timeline_start_ticks = later
                        .timeline_start_ticks
                        .checked_add(copy.duration_ticks)
                        .ok_or(ProjectEditError::ArithmeticOverflow)?;
                }
                // Keep an existing outgoing transition at its original next-clip
                // boundary, rather than creating a transition into the duplicate.
                self.tracks[track].clips[index].transition_out = None;
                self.tracks[track].clips.insert(index + 1, copy);
            }
            EditOperation::DeleteClip { clip_id } => {
                let (track_index, clip_index) = self.clip_position(&clip_id)?;
                let ripple = self.tracks[track_index].kind == TrackKind::Screen;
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
                let left_source_duration = original.source_offset_at(left_duration);
                let mut right = original.clone();
                right.id = self.unique_split_id(&original.id);
                right.timeline_start_ticks = timeline_ticks;
                right.source_start_ticks = original
                    .source_start_ticks
                    .checked_add(left_source_duration)
                    .ok_or(ProjectEditError::ArithmeticOverflow)?;
                right.duration_ticks = right_duration;
                right.source_duration_ticks = Some(
                    original
                        .source_duration_ticks()
                        .saturating_sub(left_source_duration),
                );
                self.tracks[track_index].clips[clip_index].duration_ticks = left_duration;
                self.tracks[track_index].clips[clip_index].source_duration_ticks =
                    Some(left_source_duration);
                self.tracks[track_index].clips[clip_index].transition_out = None;
                if self.tracks[track_index].kind == TrackKind::Audio {
                    // Keep fades on the original outer edges, not at the new
                    // internal cut; short pieces must still validate.
                    let left = &mut self.tracks[track_index].clips[clip_index];
                    left.audio.fade_in_ticks = original.audio.fade_in_ticks.min(left_duration);
                    left.audio.fade_out_ticks = 0;
                    right.audio.fade_in_ticks = 0;
                    right.audio.fade_out_ticks = original.audio.fade_out_ticks.min(right_duration);
                }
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

            _ => return Err(ProjectEditError::AdjustmentNotSupported),
        }
        Ok(())
    }
}
