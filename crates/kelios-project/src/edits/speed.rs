use super::*;

impl ProjectManifest {
    /// Called only by the exhaustive internal edit dispatcher.
    pub(super) fn apply_speed_edit(
        &mut self,
        operation: EditOperation,
    ) -> Result<(), ProjectEditError> {
        match operation {
            EditOperation::SetTrackSpeed {
                track_id,
                speed_milli,
            } => {
                if !matches!(speed_milli, 250 | 500 | 1_000 | 2_000 | 3_000) {
                    return Err(ProjectEditError::SpeedNotSupported);
                }
                let before=self.clone();
                let track = self
                    .tracks
                    .iter()
                    .find(|track| track.id == track_id && track.kind == TrackKind::Screen)
                    .ok_or(ProjectEditError::SpeedNotSupported)?;
                let transitions = track
                    .clips
                    .iter()
                    .filter_map(|clip| {
                        clip.transition_out
                            .map(|effect| (clip.id.clone(), effect, clip.speed_milli))
                    })
                    .collect::<Vec<_>>();
                let clip_ids = track
                    .clips
                    .iter()
                    .filter(|clip| {
                        self.assets.iter().any(|asset| {
                            asset.id == clip.asset_id && matches!(asset.kind,AssetKind::Video|AssetKind::Image)
                        })
                    })
                    .map(|clip| clip.id.clone())
                    .collect::<Vec<_>>();
                if clip_ids.is_empty() {
                    return Err(ProjectEditError::SpeedNotSupported);
                }
                for clip_id in clip_ids {
                    self.apply_edit_unchecked(EditOperation::SetClipSpeed {
                        clip_id,
                        speed_milli,
                    })?;
                }
                self.retime_track_transitions(transitions, speed_milli)?;
                self.retime_independent_content(&before,&track_id,speed_milli)?;
            }
            EditOperation::SetClipSpeed {
                clip_id,
                speed_milli,
            } => {
                if !matches!(speed_milli, 250 | 500 | 1_000 | 2_000 | 3_000) {
                    return Err(ProjectEditError::SpeedNotSupported);
                }
                let (track_index, clip_index) = self.clip_position(&clip_id)?;
                if self.tracks[track_index].kind != TrackKind::Screen
                    || !matches!(self.clip_asset_kind(&clip_id)?,AssetKind::Video|AssetKind::Image)
                {
                    return Err(ProjectEditError::SpeedNotSupported);
                }
                let original = self.tracks[track_index].clips[clip_index].clone();
                let source_duration = original.source_duration_ticks();
                let new_duration = ((u128::from(source_duration) * 1_000
                    + u128::from(speed_milli) / 2)
                    / u128::from(speed_milli))
                .max(1);
                let new_duration = u64::try_from(new_duration)
                    .map_err(|_| ProjectEditError::ArithmeticOverflow)?;
                let old_start = original.timeline_start_ticks;
                let old_end = old_start
                    .checked_add(original.duration_ticks)
                    .ok_or(ProjectEditError::ArithmeticOverflow)?;
                let delta = i64::try_from(new_duration)
                    .ok()
                    .and_then(|new| {
                        i64::try_from(original.duration_ticks)
                            .ok()
                            .and_then(|old| new.checked_sub(old))
                    })
                    .ok_or(ProjectEditError::ArithmeticOverflow)?;
                self.duration_ticks = add_signed(self.duration_ticks, delta)?;
                for track in &mut self.tracks {
                    for clip in &mut track.clips {
                        if clip.id == clip_id {
                            clip.duration_ticks = new_duration;
                            clip.source_duration_ticks = Some(source_duration);
                            clip.speed_milli = speed_milli;
                        } else if clip.timeline_start_ticks >= old_end {
                            clip.timeline_start_ticks =
                                add_signed(clip.timeline_start_ticks, delta)?;
                        } else if track.kind != TrackKind::Screen
                            && clip
                                .timeline_start_ticks
                                .saturating_add(clip.duration_ticks)
                                > old_start
                        {
                            let old_source_duration = clip.source_duration_ticks();
                            let old_clip_end = clip
                                .timeline_start_ticks
                                .saturating_add(clip.duration_ticks);
                            let mapped_start = remap_speed_tick(
                                clip.timeline_start_ticks,
                                old_start,
                                old_end,
                                new_duration,
                                delta,
                            )?;
                            let mapped_end = remap_speed_tick(
                                old_clip_end,
                                old_start,
                                old_end,
                                new_duration,
                                delta,
                            )?;
                            clip.timeline_start_ticks = mapped_start;
                            clip.duration_ticks = mapped_end.saturating_sub(mapped_start).max(1);
                            clip.source_duration_ticks = Some(old_source_duration);
                            clip.audio.fade_in_ticks =
                                clip.audio.fade_in_ticks.min(clip.duration_ticks);
                            clip.audio.fade_out_ticks = clip
                                .audio
                                .fade_out_ticks
                                .min(clip.duration_ticks.saturating_sub(clip.audio.fade_in_ticks));
                        }
                    }
                }
                for transcript in &mut self.transcripts {
                    for segment in &mut transcript.segments {
                        for word in &mut segment.words {
                            word.start_ticks = remap_speed_tick(
                                word.start_ticks,
                                old_start,
                                old_end,
                                new_duration,
                                delta,
                            )?;
                            word.end_ticks = remap_speed_tick(
                                word.end_ticks,
                                old_start,
                                old_end,
                                new_duration,
                                delta,
                            )?;
                            word.end_ticks = word.end_ticks.max(word.start_ticks.saturating_add(1));
                        }
                        if let (Some(first), Some(last)) =
                            (segment.words.first(), segment.words.last())
                        {
                            segment.start_ticks = first.start_ticks;
                            segment.end_ticks = last.end_ticks;
                        }
                    }
                }
            }

            _ => return Err(ProjectEditError::AdjustmentNotSupported),
        }
        Ok(())
    }
}
