use super::*;

impl ProjectManifest {
    /// A half-open interval may touch another clip, but never overlap it.
    /// Shared by drop feedback and the authoritative transactional edit.
    pub fn validate_element_track_move(
        &self,
        clip_id: &str,
        track_id: &str,
        start: u64,
    ) -> Result<(), ProjectEditError> {
        self.validate_independent_track_move(clip_id, track_id, start, TrackKind::Stickers)
    }

    pub fn validate_audio_track_move(
        &self,
        clip_id: &str,
        track_id: &str,
        start: u64,
    ) -> Result<(), ProjectEditError> {
        self.validate_independent_track_move(clip_id, track_id, start, TrackKind::Audio)
    }

    pub(super) fn validate_independent_track_move(
        &self,
        clip_id: &str,
        track_id: &str,
        start: u64,
        kind: TrackKind,
    ) -> Result<(), ProjectEditError> {
        let (source, index) = self.clip_position(clip_id)?;
        let target = self
            .tracks
            .iter()
            .find(|track| track.id == track_id)
            .ok_or(ProjectEditError::TrackNotFound)?;
        if self.tracks[source].kind != kind || target.kind != kind {
            return Err(if kind == TrackKind::Audio {
                ProjectEditError::AudioTrackRequired
            } else {
                ProjectEditError::ElementTrackRequired
            });
        }
        let clip = &self.tracks[source].clips[index];
        let end = start
            .checked_add(clip.duration_ticks)
            .ok_or(ProjectEditError::ArithmeticOverflow)?;
        if kind != TrackKind::Audio && end > self.duration_ticks {
            return Err(ProjectEditError::EditOutsideBounds);
        }
        if target.clips.iter().any(|other| {
            other.id != clip_id
                && start
                    < other
                        .timeline_start_ticks
                        .saturating_add(other.duration_ticks)
                && other.timeline_start_ticks < end
        }) {
            return Err(if kind == TrackKind::Audio {
                ProjectEditError::AudioTrackOccupied
            } else {
                ProjectEditError::ElementTrackOccupied
            });
        }
        Ok(())
    }
    /// Called only by the exhaustive internal edit dispatcher.
    pub(super) fn apply_assets_edit(
        &mut self,
        operation: EditOperation,
    ) -> Result<(), ProjectEditError> {
        match operation {
            EditOperation::DuplicateElement { clip_id } => {
                let (source, index) = self.clip_position(&clip_id)?;
                if self.tracks[source].kind != TrackKind::Stickers {
                    return Err(ProjectEditError::ElementTrackRequired);
                }
                let mut copy = self.tracks[source].clips[index].clone();
                copy.id = self.unique_clip_id(&format!("{}-copy", copy.id));
                // A duplicate intentionally overlaps the source, so place it
                // on its own layer without changing timing or appearance.
                self.tracks.push(ProjectTrack {
                    id: self.unique_track_id("stickers"),
                    kind: TrackKind::Stickers,
                    name: TrackKind::Stickers.display_name().into(),
                    muted: self.tracks[source].muted,
                    clips: vec![copy],
                });
            }
            EditOperation::MoveElementToTrack {
                clip_id,
                track_id,
                timeline_start_ticks,
            } => {
                self.validate_element_track_move(&clip_id, &track_id, timeline_start_ticks)?;
                let (source, index) = self.clip_position(&clip_id)?;
                let mut clip = self.tracks[source].clips.remove(index);
                clip.timeline_start_ticks = timeline_start_ticks;
                let target = self
                    .tracks
                    .iter_mut()
                    .find(|track| track.id == track_id)
                    .ok_or(ProjectEditError::TrackNotFound)?;
                target.clips.push(clip);
                target.clips.sort_by_key(|clip| clip.timeline_start_ticks);
            }
            EditOperation::AddAssetToTimeline {
                asset_id,
                timeline_start_ticks,
                as_element,
            } => {
                let asset = self
                    .assets
                    .iter()
                    .find(|asset| asset.id == asset_id)
                    .ok_or(ProjectEditError::AssetNotFound)?
                    .clone();
                if asset.kind == AssetKind::Image && asset.is_element && !as_element {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                if as_element
                    && let Some(stored_asset) = self
                        .assets
                        .iter_mut()
                        .find(|stored_asset| stored_asset.id == asset_id)
                {
                    stored_asset.is_element = true;
                }
                let kind = match asset.kind {
                    AssetKind::Image if as_element => TrackKind::Stickers,
                    AssetKind::Video | AssetKind::Image if !as_element => TrackKind::Media,
                    AssetKind::Audio => TrackKind::Audio,
                    _ => return Err(ProjectEditError::AdjustmentNotSupported),
                };
                let available_ticks = self.duration_ticks.saturating_sub(timeline_start_ticks);
                let imported_audio = asset.kind == AssetKind::Audio && !as_element;
                let starts_empty = self.duration_ticks == 0 && timeline_start_ticks == 0
                    && !self.has_timeline_content();
                if (imported_audio && asset.duration_ticks == 0)
                    || timeline_start_ticks > self.duration_ticks
                    || (available_ticks == 0 && !imported_audio && !starts_empty)
                {
                    return Err(ProjectEditError::EditOutsideBounds);
                }
                let speed_milli=self.whole_track_speed_milli();
                let source_duration=if as_element {asset.duration_ticks.min(3*u64::from(self.timebase.ticks_per_second)).max(1)}else{asset.duration_ticks};
                let adjusted_duration=self.duration_at_track_speed(source_duration)?;
                let duration_ticks = if imported_audio || starts_empty {
                    adjusted_duration
                } else if as_element {
                    adjusted_duration.min(available_ticks).max(1)
                } else {
                    adjusted_duration.min(available_ticks).max(1)
                };
                let end = timeline_start_ticks
                    .checked_add(duration_ticks)
                    .ok_or(ProjectEditError::ArithmeticOverflow)?;
                self.duration_ticks = self.duration_ticks.max(end);
                let track_index = if let Some(index) = self.tracks.iter().position(|track| {
                    track.kind == kind
                        && (!(as_element || imported_audio)
                            || (!track.muted
                                && track.clips.iter().all(|clip| {
                                    end <= clip.timeline_start_ticks
                                        || timeline_start_ticks
                                            >= clip
                                                .timeline_start_ticks
                                                .saturating_add(clip.duration_ticks)
                                })))
                }) {
                    index
                } else {
                    self.tracks.push(ProjectTrack {
                        id: self.unique_track_id(kind.stable_name()),
                        kind,
                        name: kind.display_name().to_owned(),
                        muted: false,
                        clips: Vec::new(),
                    });
                    self.tracks.len() - 1
                };
                let clip_id = self.unique_clip_id(&format!("clip-{}", asset.id));
                let mut visual = VisualAdjustment::default();
                if kind == TrackKind::Stickers {
                    visual.scale_milli = 350;
                }
                self.tracks[track_index].clips.push(TimelineClip {
                    id: clip_id,
                    asset_id,
                    timeline_start_ticks,
                    source_start_ticks: 0,
                    duration_ticks,
                    source_duration_ticks: Some(if imported_audio {source_duration}else{u64::try_from((u128::from(duration_ticks)*u128::from(speed_milli)+500)/1000).map_err(|_|ProjectEditError::ArithmeticOverflow)?.min(source_duration).max(1)}),
                    speed_milli,
                    visual,
                    audio: AudioAdjustment::default(),
                    transition_out: None,
                });
                self.tracks[track_index]
                    .clips
                    .sort_by_key(|clip| clip.timeline_start_ticks);
            }
            EditOperation::AppendAssetToVideoTrack { asset_id } => {
                let asset = self
                    .assets
                    .iter()
                    .find(|asset| asset.id == asset_id)
                    .ok_or(ProjectEditError::AssetNotFound)?
                    .clone();
                if asset.is_element
                    || !matches!(asset.kind, AssetKind::Video | AssetKind::Image)
                    || asset.duration_ticks == 0
                {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let track_index = self
                    .tracks
                    .iter()
                    .position(|track| track.kind == TrackKind::Screen)
                    .ok_or(ProjectEditError::TrackNotFound)?;
                let timeline_start_ticks = self.tracks[track_index]
                    .clips
                    .iter()
                    .map(|clip| {
                        clip.timeline_start_ticks
                            .saturating_add(clip.duration_ticks)
                    })
                    .max()
                    .unwrap_or(0);
                let speed_milli=self.whole_track_speed_milli();
                let duration_ticks = self.duration_at_track_speed(asset.duration_ticks)?;
                self.duration_ticks = self.duration_ticks.max(
                    timeline_start_ticks
                        .checked_add(duration_ticks)
                        .ok_or(ProjectEditError::ArithmeticOverflow)?,
                );
                let clip_id = self.unique_clip_id(&format!("clip-{}", asset.id));
                self.tracks[track_index].clips.push(TimelineClip {
                    id: clip_id,
                    asset_id,
                    timeline_start_ticks,
                    source_start_ticks: 0,
                    duration_ticks,
                    source_duration_ticks: Some(asset.duration_ticks),
                    speed_milli,
                    visual: VisualAdjustment::default(),
                    audio: AudioAdjustment::default(),
                    transition_out: None,
                });
            }

            _ => return Err(ProjectEditError::AdjustmentNotSupported),
        }
        Ok(())
    }
}
