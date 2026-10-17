use super::*;

impl ProjectManifest {
    /// Duration remaining up to the main video end, never an implicit extension.
    pub fn audio_duration_trimmed_to_video(&self, clip_id: &str) -> Result<u64, ProjectEditError> {
        let (track, index) = self.clip_position(clip_id)?;
        let clip = &self.tracks[track].clips[index];
        if !matches!(
            self.tracks[track].kind,
            TrackKind::Audio | TrackKind::SoundEffects | TrackKind::GeneratedVoice
        ) || self.clip_asset_kind(clip_id)? != AssetKind::Audio
        {
            return Err(ProjectEditError::AdjustmentNotSupported);
        }
        let end = self
            .tracks
            .iter()
            .filter(|track| track.kind == TrackKind::Screen)
            .flat_map(|track| &track.clips)
            .map(|clip| {
                clip.timeline_start_ticks
                    .saturating_add(clip.duration_ticks)
            })
            .max()
            .ok_or(ProjectEditError::EditOutsideBounds)?;
        if clip.timeline_start_ticks >= end {
            return Err(ProjectEditError::AudioStartsAfterVideo);
        }
        Ok(clip.duration_ticks.min(end - clip.timeline_start_ticks))
    }
    /// Called only by the exhaustive internal edit dispatcher.
    pub(super) fn apply_audio_edit(
        &mut self,
        operation: EditOperation,
    ) -> Result<(), ProjectEditError> {
        match operation {
            EditOperation::TrimAudioToVideoEnd { clip_id } => {
                let duration = self.audio_duration_trimmed_to_video(&clip_id)?;
                let clip = self.clip_mut(&clip_id)?;
                clip.source_duration_ticks = Some(clip.source_offset_at(duration));
                clip.duration_ticks = duration;
                let total_fades =
                    u128::from(clip.audio.fade_in_ticks) + u128::from(clip.audio.fade_out_ticks);
                if total_fades > u128::from(duration) {
                    clip.audio.fade_in_ticks = (u128::from(clip.audio.fade_in_ticks)
                        * u128::from(duration)
                        / total_fades) as u64;
                    clip.audio.fade_out_ticks = duration - clip.audio.fade_in_ticks;
                }
            }
            EditOperation::DuplicateAudio { clip_id } => {
                let (source, index) = self.clip_position(&clip_id)?;
                if self.tracks[source].kind != TrackKind::Audio {
                    return Err(ProjectEditError::AudioTrackRequired);
                }
                let mut copy = self.tracks[source].clips[index].clone();
                copy.id = self.unique_clip_id(&format!("{}-copy", copy.id));
                self.tracks.push(ProjectTrack {
                    id: self.unique_track_id("audio"),
                    kind: TrackKind::Audio,
                    name: TrackKind::Audio.display_name().into(),
                    muted: self.tracks[source].muted,
                    clips: vec![copy],
                });
            }
            EditOperation::MoveAudioToTrack {
                clip_id,
                track_id,
                timeline_start_ticks,
            } => {
                self.validate_audio_track_move(&clip_id, &track_id, timeline_start_ticks)?;
                let (source, index) = self.clip_position(&clip_id)?;
                let mut clip = self.tracks[source].clips.remove(index);
                clip.timeline_start_ticks = timeline_start_ticks;
                let end = timeline_start_ticks
                    .checked_add(clip.duration_ticks)
                    .ok_or(ProjectEditError::ArithmeticOverflow)?;
                self.duration_ticks = self.duration_ticks.max(end);
                let target = self
                    .tracks
                    .iter_mut()
                    .find(|track| track.id == track_id)
                    .ok_or(ProjectEditError::TrackNotFound)?;
                target.clips.push(clip);
                target.clips.sort_by_key(|clip| clip.timeline_start_ticks);
            }
            EditOperation::SetAudio {
                clip_id,
                gain_milli,
                muted,
            } => {
                if !self.clip_has_audio(&clip_id) {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let audio = &mut self.clip_mut(&clip_id)?.audio;
                audio.gain_milli = gain_milli;
                audio.muted = muted;
            }
            EditOperation::SetAudioFades {
                clip_id,
                fade_in_ticks,
                fade_out_ticks,
            } => {
                if !self.clip_has_audio(&clip_id) {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let audio = &mut self.clip_mut(&clip_id)?.audio;
                audio.fade_in_ticks = fade_in_ticks;
                audio.fade_out_ticks = fade_out_ticks;
            }
            EditOperation::PatchAudioFades {
                clip_id,
                fade_in_ticks,
                fade_out_ticks,
            } => {
                if !self.clip_has_audio(&clip_id) {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let audio = &mut self.clip_mut(&clip_id)?.audio;
                if let Some(value) = fade_in_ticks {
                    audio.fade_in_ticks = value;
                }
                if let Some(value) = fade_out_ticks {
                    audio.fade_out_ticks = value;
                }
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
                        | TrackKind::Audio
                        | TrackKind::SoundEffects
                        | TrackKind::GeneratedVoice
                ) {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                track.muted = muted;
            }

            _ => return Err(ProjectEditError::AdjustmentNotSupported),
        }
        Ok(())
    }
}
