use super::*;

impl ProjectManifest {
    /// Duration remaining up to the main video end, never an implicit extension.
    pub fn audio_duration_trimmed_to_video(&self, clip_id: &str) -> Result<u64, ProjectEditError> {
        let (track, index) = self.clip_position(clip_id)?;
        let clip = &self.tracks[track].clips[index];
        if !matches!(self.tracks[track].kind, TrackKind::Audio | TrackKind::SoundEffects | TrackKind::GeneratedVoice)
            || self.clip_asset_kind(clip_id)? != AssetKind::Audio {
            return Err(ProjectEditError::AdjustmentNotSupported);
        }
        let end = self.tracks.iter().filter(|track|track.kind == TrackKind::Screen)
            .flat_map(|track| &track.clips)
            .map(|clip|clip.timeline_start_ticks.saturating_add(clip.duration_ticks)).max()
            .ok_or(ProjectEditError::EditOutsideBounds)?;
        if clip.timeline_start_ticks >= end { return Err(ProjectEditError::AudioStartsAfterVideo); }
        Ok(clip.duration_ticks.min(end - clip.timeline_start_ticks))
    }
    /// A half-open interval may touch another clip, but never overlap it.
    /// Shared by drop feedback and the authoritative transactional edit.
    pub fn validate_element_track_move(&self, clip_id: &str, track_id: &str, start: u64) -> Result<(), ProjectEditError> {
        self.validate_independent_track_move(clip_id, track_id, start, TrackKind::Stickers)
    }

    pub fn validate_audio_track_move(&self, clip_id: &str, track_id: &str, start: u64) -> Result<(), ProjectEditError> {
        self.validate_independent_track_move(clip_id, track_id, start, TrackKind::Audio)
    }

    fn validate_independent_track_move(&self, clip_id: &str, track_id: &str, start: u64, kind: TrackKind) -> Result<(), ProjectEditError> {
        let (source, index) = self.clip_position(clip_id)?;
        let target = self.tracks.iter().find(|track| track.id == track_id)
            .ok_or(ProjectEditError::TrackNotFound)?;
        if self.tracks[source].kind != kind || target.kind != kind {
            return Err(if kind == TrackKind::Audio {ProjectEditError::AudioTrackRequired}else{ProjectEditError::ElementTrackRequired});
        }
        let clip = &self.tracks[source].clips[index];
        let end = start.checked_add(clip.duration_ticks).ok_or(ProjectEditError::ArithmeticOverflow)?;
        if kind != TrackKind::Audio && end > self.duration_ticks { return Err(ProjectEditError::EditOutsideBounds); }
        if target.clips.iter().any(|other| other.id != clip_id && start < other.timeline_start_ticks.saturating_add(other.duration_ticks) && other.timeline_start_ticks < end) {
            return Err(if kind == TrackKind::Audio {ProjectEditError::AudioTrackOccupied}else{ProjectEditError::ElementTrackOccupied});
        }
        Ok(())
    }
    /// Applies an ordered group as one all-or-nothing in-memory transaction.
    /// Native callers must bound input and persist/publish only the final result.
    pub fn apply_edits(&mut self, operations: &[EditOperation]) -> Result<(), ProjectEditError> {
        if operations.is_empty() { return Ok(()); }
        if operations.len() == 1 { return self.apply_edit(operations[0].clone()); }
        let mut candidate = self.clone();
        for operation in operations {
            candidate.apply_edit(operation.clone())?;
        }
        *self = candidate;
        Ok(())
    }
    /// Applies one non-destructive edit transactionally. The manifest is only
    /// replaced after the complete result passes project validation.
    pub fn apply_edit(&mut self, operation: EditOperation) -> Result<(), ProjectEditError> {
        let copied_filter=match &operation {
            EditOperation::Split {clip_id,..}|EditOperation::DuplicateVideo {clip_id}=>self.clip_video_adjustments.get(clip_id).copied(),
            _=>None,
        };
        let old_filter_ids=copied_filter.map(|_|self.tracks.iter().flat_map(|track|&track.clips).map(|clip|clip.id.clone()).collect::<HashSet<_>>());
        let audio_position_edit=match &operation {
            EditOperation::TrimStart{clip_id,..}|EditOperation::TrimEnd{clip_id,..}|EditOperation::Move{clip_id,..}
                if self.clip_position(clip_id).is_ok_and(|(track,_)|self.tracks[track].kind == TrackKind::Audio)=>Some(clip_id.clone()),
            _=>None,
        };
        let trim_audio=audio_position_edit.is_some() && matches!(&operation,EditOperation::TrimStart{..}|EditOperation::TrimEnd{..});
        let changes_extent = operation.changes_timeline_extent();
        let sync_recording_sidecars = self.edit_changes_screen_timing(&operation);
        let mut edited = self.clone();
        edited.apply_edit_unchecked(operation)?;
        if let (Some(settings),Some(old_ids))=(copied_filter,old_filter_ids) {
            for clip in edited.tracks.iter().filter(|track|track.kind==TrackKind::Screen).flat_map(|track|&track.clips).filter(|clip|!old_ids.contains(&clip.id)) {
                edited.clip_video_adjustments.insert(clip.id.clone(),settings);
            }
        }
        if let Some(id)=audio_position_edit {
            let (track,index)=edited.clip_position(&id)?;
            let clip=&mut edited.tracks[track].clips[index];
            if trim_audio {
                let sum=u128::from(clip.audio.fade_in_ticks)+u128::from(clip.audio.fade_out_ticks);
                if sum>u128::from(clip.duration_ticks) {
                    clip.audio.fade_in_ticks=(u128::from(clip.audio.fade_in_ticks)*u128::from(clip.duration_ticks)/sum) as u64;
                    clip.audio.fade_out_ticks=clip.duration_ticks-clip.audio.fade_in_ticks;
                }
            }
            let start=clip.timeline_start_ticks;
            let track_id=edited.tracks[track].id.clone();
            edited.validate_audio_track_move(&id,&track_id,start)?;
        }
        if sync_recording_sidecars {
            edited.sync_recording_sidecars();
        }
        edited.normalize_clip_effects();
        // Independent element/audio lanes are allocated on demand. Retire
        // empty lanes, but keep capture tracks and all original source assets.
        edited.tracks.retain(|track| {
            !matches!(track.kind, TrackKind::Stickers | TrackKind::Audio) || !track.clips.is_empty()
        });
        if edited.caption_voice_track_id.as_ref().is_some_and(|id|!edited.tracks.iter().any(|t|&t.id==id)) {edited.caption_voice_track_id=None;}
        let active_ids=edited.tracks.iter().flat_map(|t|&t.clips).map(|c|c.id.as_str()).collect::<HashSet<_>>();
        edited.caption_voice_clip_ids.retain(|id|active_ids.contains(id.as_str()));
        edited.clip_video_adjustments.retain(|id,_|active_ids.contains(id.as_str()));
        if changes_extent { edited.refresh_edited_duration()?; }
        edited.retire_unused_voiceovers();
        edited.validate().map_err(ProjectEditError::InvalidResult)?;
        *self = edited;
        Ok(())
    }

    fn edit_changes_screen_timing(&self, operation: &EditOperation) -> bool {
        match operation {
            EditOperation::TrimStart { clip_id, .. }
            | EditOperation::TrimEnd { clip_id, .. }
            | EditOperation::Split { clip_id, .. }
            | EditOperation::Move { clip_id, .. }
            | EditOperation::SetClipSpeed { clip_id, .. }
            | EditOperation::DeleteClip { clip_id }
            | EditOperation::DuplicateVideo { clip_id } => self
                .clip_position(clip_id)
                .is_ok_and(|(track, _)| self.tracks[track].kind == TrackKind::Screen),
            EditOperation::StitchTrack { track_id } => self
                .tracks
                .iter()
                .any(|track| track.id == *track_id && track.kind == TrackKind::Screen),
            EditOperation::SetTrackSpeed { track_id, .. } => self
                .tracks
                .iter()
                .any(|track| track.id == *track_id && track.kind == TrackKind::Screen),
            _ => false,
        }
    }

    /// Camera, microphone, system-audio, and annotation files share the
    /// original screen capture clock. Mirror the edited original-screen
    /// ranges into those sidecar lanes while leaving imported tracks alone.
    fn sync_recording_sidecars(&mut self) {
        let Some(owner) = self.recording_source_asset_id.clone() else {
            return;
        };
        let source_clips = self
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Screen)
            .map(|track| {
                track
                    .clips
                    .iter()
                    .filter(|clip| clip.asset_id == owner)
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let asset_durations = self
            .assets
            .iter()
            .map(|asset| (asset.id.clone(), asset.duration_ticks))
            .collect::<std::collections::HashMap<_, _>>();
        for track in &mut self.tracks {
            if !matches!(
                track.kind,
                TrackKind::Camera
                    | TrackKind::Microphone
                    | TrackKind::SystemAudio
                    | TrackKind::Annotations
            ) {
                continue;
            }
            let Some(default_clip) = track.clips.first().cloned() else {
                continue;
            };
            let asset_id = default_clip.asset_id.clone();
            let asset_duration = asset_durations.get(&asset_id).copied().unwrap_or(0);
            let previous = track.clips.clone();
            if track.kind == TrackKind::Camera {
                let track_id = track.id.clone();
                // Camera clips encode recorded placement/shape and visibility
                // intervals. Intersect each interval with the edited screen
                // source ranges instead of stretching one layout over a clip.
                track.clips = source_clips
                    .iter()
                    .flat_map(|screen| {
                        let track_id = &track_id;
                        let screen_start = screen.source_start_ticks;
                        let screen_end = screen_start
                            .saturating_add(screen.source_duration_ticks())
                            .min(asset_duration);
                        previous
                            .iter()
                            .enumerate()
                            .filter_map(move |(index, layout)| {
                                let start = screen_start.max(layout.source_start_ticks);
                                let end = screen_end.min(
                                    layout
                                        .source_start_ticks
                                        .saturating_add(layout.source_duration_ticks()),
                                );
                                if end <= start {
                                    return None;
                                }
                                let offset = screen.timeline_offset_at(start - screen_start);
                                let end_offset = screen.timeline_offset_at(end - screen_start);
                                let duration = end_offset.saturating_sub(offset);
                                if duration == 0 {
                                    return None;
                                }
                                let mut linked = layout.clone();
                                linked.id =
                                    format!("{track_id}-linked-{}-layout-{index}", screen.id);
                                linked.timeline_start_ticks =
                                    screen.timeline_start_ticks.saturating_add(offset);
                                linked.source_start_ticks = start;
                                linked.duration_ticks = duration;
                                linked.source_duration_ticks = Some(end - start);
                                linked.speed_milli = screen.speed_milli;
                                linked.transition_out = None;
                                Some(linked)
                            })
                    })
                    .collect();
                continue;
            }
            track.clips = source_clips
                .iter()
                .filter_map(|screen_clip| {
                    let available = asset_duration.saturating_sub(screen_clip.source_start_ticks);
                    let source_duration = screen_clip.source_duration_ticks().min(available);
                    let duration_ticks = screen_clip.timeline_offset_at(source_duration);
                    if duration_ticks == 0 {
                        return None;
                    }
                    let mut linked = previous
                        .iter()
                        .find(|clip| {
                            let end = clip
                                .source_start_ticks
                                .saturating_add(clip.source_duration_ticks());
                            screen_clip.source_start_ticks >= clip.source_start_ticks
                                && screen_clip.source_start_ticks < end
                        })
                        .cloned()
                        .unwrap_or_else(|| default_clip.clone());
                    linked.id = format!("{}-linked-{}", track.id, screen_clip.id);
                    linked.asset_id = asset_id.clone();
                    linked.timeline_start_ticks = screen_clip.timeline_start_ticks;
                    linked.source_start_ticks = screen_clip.source_start_ticks;
                    linked.duration_ticks = duration_ticks;
                    linked.source_duration_ticks = Some(source_duration);
                    linked.speed_milli = screen_clip.speed_milli;
                    linked.transition_out = None;
                    linked.audio.fade_in_ticks = linked.audio.fade_in_ticks.min(duration_ticks);
                    linked.audio.fade_out_ticks = linked.audio.fade_out_ticks.min(duration_ticks);
                    if linked
                        .audio
                        .fade_in_ticks
                        .saturating_add(linked.audio.fade_out_ticks)
                        > duration_ticks
                    {
                        linked.audio.fade_out_ticks =
                            duration_ticks.saturating_sub(linked.audio.fade_in_ticks);
                    }
                    Some(linked)
                })
                .collect();
        }
    }

    pub(super) fn apply_edit_unchecked(&mut self, operation: EditOperation) -> Result<(), ProjectEditError> {
        match operation {
            EditOperation::TransformSelection { ids, mode, delta_ticks } => {
                self.transform_selection(&ids, mode, delta_ticks)?;
            }
            EditOperation::SetZoomOverride { zoom } => {
                if let Some(existing)=self.zoom_overrides.iter_mut().find(|v|v.id==zoom.id) { *existing=zoom; }
                else { self.zoom_overrides.push(zoom); }
                self.zoom_overrides.sort_by_key(|v|v.start_ticks);
            }
            EditOperation::RemoveZoomOverride { id } => {
                let index=self.zoom_overrides.iter().position(|v|v.id==id).ok_or(ProjectEditError::AdjustmentNotSupported)?;
                self.zoom_overrides.remove(index);
            }
            EditOperation::PatchCameraLayout { clip_id, mask, composition } => {
                let (track,index)=self.clip_position(&clip_id)?;
                if self.tracks[track].kind!=TrackKind::Camera || (mask.is_none() && composition.is_none()) { return Err(ProjectEditError::AdjustmentNotSupported); }
                let visual=&mut self.tracks[track].clips[index].visual;
                if let Some(mask)=mask { visual.mask=mask; }
                if let Some(composition)=composition { visual.composition=Some(composition); }
            }
            EditOperation::SetDrawingDocument { asset_id, document } => {
                if !self.assets.iter().any(|a|a.id==asset_id && a.kind==AssetKind::Annotations) { return Err(ProjectEditError::AdjustmentNotSupported); }
                if let Some(existing)=self.drawing_documents.iter_mut().find(|v|v.asset_id==asset_id) { existing.document=document; }
                else { self.drawing_documents.push(DrawingDocumentOverride {asset_id,document}); }
            }
            EditOperation::ResetDrawingDocument { asset_id } => {
                let index=self.drawing_documents.iter().position(|v|v.asset_id==asset_id).ok_or(ProjectEditError::AdjustmentNotSupported)?;
                self.drawing_documents.remove(index);
            }
            EditOperation::SetTrackSpeed {
                track_id,
                speed_milli,
            } => {
                if !matches!(speed_milli, 250 | 500 | 1_000 | 2_000 | 3_000) {
                    return Err(ProjectEditError::SpeedNotSupported);
                }
                let track = self
                    .tracks
                    .iter()
                    .find(|track| track.id == track_id && track.kind == TrackKind::Screen)
                    .ok_or(ProjectEditError::SpeedNotSupported)?;
                let clip_ids = track
                    .clips
                    .iter()
                    .filter(|clip| {
                        self.assets.iter().any(|asset| {
                            asset.id == clip.asset_id && asset.kind == AssetKind::Video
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
                    || self.clip_asset_kind(&clip_id)? != AssetKind::Video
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
                let clip = self.clip_mut(&clip_id)?;
                if delta_ticks < 0 && clip.speed_milli != 1_000 {
                    return Err(ProjectEditError::SpeedNotSupported);
                }
                let source_removed = if delta_ticks >= 0 {
                    clip.source_duration_ticks().saturating_sub(
                        clip.source_offset_at(
                            clip.duration_ticks.saturating_sub(delta_ticks as u64),
                        ),
                    )
                } else {
                    delta_ticks.unsigned_abs()
                };
                clip.source_duration_ticks = Some(if delta_ticks >= 0 {
                    clip.source_duration_ticks().saturating_sub(source_removed)
                } else {
                    clip.source_duration_ticks().saturating_add(source_removed)
                });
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
                let ripple = self.tracks[track_index].kind == TrackKind::Screen;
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
            EditOperation::TrimAudioToVideoEnd { clip_id } => {
                let duration = self.audio_duration_trimmed_to_video(&clip_id)?;
                let clip = self.clip_mut(&clip_id)?;
                clip.source_duration_ticks = Some(clip.source_offset_at(duration));
                clip.duration_ticks = duration;
                let total_fades = u128::from(clip.audio.fade_in_ticks) + u128::from(clip.audio.fade_out_ticks);
                if total_fades > u128::from(duration) {
                    clip.audio.fade_in_ticks = (u128::from(clip.audio.fade_in_ticks) * u128::from(duration) / total_fades) as u64;
                    clip.audio.fade_out_ticks = duration - clip.audio.fade_in_ticks;
                }
            }
            EditOperation::DuplicateAudio { clip_id } => {
                let (source,index)=self.clip_position(&clip_id)?;
                if self.tracks[source].kind != TrackKind::Audio {return Err(ProjectEditError::AudioTrackRequired);}
                let mut copy=self.tracks[source].clips[index].clone();
                copy.id=self.unique_clip_id(&format!("{}-copy",copy.id));
                self.tracks.push(ProjectTrack {id:self.unique_track_id("audio"),kind:TrackKind::Audio,name:TrackKind::Audio.display_name().into(),muted:self.tracks[source].muted,clips:vec![copy]});
            }
            EditOperation::MoveAudioToTrack {clip_id,track_id,timeline_start_ticks} => {
                self.validate_audio_track_move(&clip_id,&track_id,timeline_start_ticks)?;
                let (source,index)=self.clip_position(&clip_id)?;
                let mut clip=self.tracks[source].clips.remove(index);
                clip.timeline_start_ticks=timeline_start_ticks;
                let end=timeline_start_ticks.checked_add(clip.duration_ticks).ok_or(ProjectEditError::ArithmeticOverflow)?;
                self.duration_ticks=self.duration_ticks.max(end);
                let target=self.tracks.iter_mut().find(|track|track.id==track_id).ok_or(ProjectEditError::TrackNotFound)?;
                target.clips.push(clip);
                target.clips.sort_by_key(|clip|clip.timeline_start_ticks);
            }
            EditOperation::DuplicateElement { clip_id } => {
                let (source, index) = self.clip_position(&clip_id)?;
                if self.tracks[source].kind != TrackKind::Stickers { return Err(ProjectEditError::ElementTrackRequired); }
                let mut copy = self.tracks[source].clips[index].clone();
                copy.id = self.unique_clip_id(&format!("{}-copy", copy.id));
                // A duplicate intentionally overlaps the source, so place it
                // on its own layer without changing timing or appearance.
                self.tracks.push(ProjectTrack {
                    id: self.unique_track_id("stickers"), kind: TrackKind::Stickers,
                    name: TrackKind::Stickers.display_name().into(),
                    muted: self.tracks[source].muted, clips: vec![copy],
                });
            }
            EditOperation::MoveElementToTrack { clip_id, track_id, timeline_start_ticks } => {
                self.validate_element_track_move(&clip_id, &track_id, timeline_start_ticks)?;
                let (source, index) = self.clip_position(&clip_id)?;
                let mut clip = self.tracks[source].clips.remove(index);
                clip.timeline_start_ticks = timeline_start_ticks;
                let target = self.tracks.iter_mut().find(|track| track.id == track_id)
                    .ok_or(ProjectEditError::TrackNotFound)?;
                target.clips.push(clip);
                target.clips.sort_by_key(|clip| clip.timeline_start_ticks);
            }
            EditOperation::DuplicateVideo { clip_id } => {
                let (track,index)=self.clip_position(&clip_id)?;
                if self.tracks[track].kind!=TrackKind::Screen
                    || !matches!(self.clip_asset_kind(&clip_id)?,AssetKind::Video|AssetKind::Image) {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let mut copy=self.tracks[track].clips[index].clone();
                copy.id=self.unique_clip_id(&format!("{}-copy",copy.id));
                copy.timeline_start_ticks=copy.timeline_start_ticks.checked_add(copy.duration_ticks)
                    .ok_or(ProjectEditError::ArithmeticOverflow)?;
                for later in &mut self.tracks[track].clips[index+1..] {
                    later.timeline_start_ticks=later.timeline_start_ticks.checked_add(copy.duration_ticks)
                        .ok_or(ProjectEditError::ArithmeticOverflow)?;
                }
                // Keep an existing outgoing transition at its original next-clip
                // boundary, rather than creating a transition into the duplicate.
                self.tracks[track].clips[index].transition_out=None;
                self.tracks[track].clips.insert(index+1,copy);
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
                    let left=&mut self.tracks[track_index].clips[clip_index];
                    left.audio.fade_in_ticks=original.audio.fade_in_ticks.min(left_duration);
                    left.audio.fade_out_ticks=0;
                    right.audio.fade_in_ticks=0;
                    right.audio.fade_out_ticks=original.audio.fade_out_ticks.min(right_duration);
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
            EditOperation::PatchAudioFades { clip_id, fade_in_ticks, fade_out_ticks } => {
                if !self.clip_has_audio(&clip_id) {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let audio = &mut self.clip_mut(&clip_id)?.audio;
                if let Some(value) = fade_in_ticks { audio.fade_in_ticks = value; }
                if let Some(value) = fade_out_ticks { audio.fade_out_ticks = value; }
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
                if (imported_audio && asset.duration_ticks == 0) || timeline_start_ticks > self.duration_ticks
                    || (available_ticks == 0 && !imported_audio) { return Err(ProjectEditError::EditOutsideBounds); }
                let duration_ticks = if imported_audio { asset.duration_ticks }
                    else if as_element { asset.duration_ticks.min(available_ticks).min(3 * u64::from(self.timebase.ticks_per_second)).max(1) }
                    else { asset.duration_ticks.min(available_ticks).max(1) };
                let end = timeline_start_ticks.checked_add(duration_ticks).ok_or(ProjectEditError::ArithmeticOverflow)?;
                self.duration_ticks = self.duration_ticks.max(end);
                let track_index =
                    if let Some(index) = self.tracks.iter().position(|track| track.kind == kind && (!(as_element || imported_audio) || (!track.muted && track.clips.iter().all(|clip| end <= clip.timeline_start_ticks || timeline_start_ticks >= clip.timeline_start_ticks.saturating_add(clip.duration_ticks))))) {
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
                    source_duration_ticks: None,
                    speed_milli: 1_000,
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
                let duration_ticks = asset.duration_ticks;
                self.duration_ticks = self.duration_ticks.max(timeline_start_ticks
                    .checked_add(duration_ticks)
                    .ok_or(ProjectEditError::ArithmeticOverflow)?);
                let clip_id = self.unique_clip_id(&format!("clip-{}", asset.id));
                self.tracks[track_index].clips.push(TimelineClip {
                    id: clip_id,
                    asset_id,
                    timeline_start_ticks,
                    source_start_ticks: 0,
                    duration_ticks,
                    source_duration_ticks: None,
                    speed_milli: 1_000,
                    visual: VisualAdjustment::default(),
                    audio: AudioAdjustment::default(),
                    transition_out: None,
                });
            }
            EditOperation::SetElementVisual {
                clip_id,
                position_x_milli,
                position_y_milli,
                scale_milli,
                opacity_milli,
                rotation_milli_degrees,
                entrance_animation,
                exit_animation,
                animation_duration_ticks,
            } => {
                let (track_index, clip_index) = self.clip_position(&clip_id)?;
                if self.tracks[track_index].kind != TrackKind::Stickers
                    || self.clip_asset_kind(&clip_id)? != AssetKind::Image
                {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let visual = &mut self.tracks[track_index].clips[clip_index].visual;
                visual.position_x_milli = position_x_milli;
                visual.position_y_milli = position_y_milli;
                visual.scale_milli = scale_milli;
                visual.opacity_milli = opacity_milli;
                visual.rotation_milli_degrees = rotation_milli_degrees;
                visual.entrance_animation = entrance_animation;
                visual.exit_animation = exit_animation;
                visual.animation_duration_ticks = animation_duration_ticks;
            }
            EditOperation::PatchElementVisual { clip_id, patch } => {
                let (track_index, clip_index) = self.clip_position(&clip_id)?;
                if self.tracks[track_index].kind != TrackKind::Stickers
                    || self.clip_asset_kind(&clip_id)? != AssetKind::Image {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let visual = &mut self.tracks[track_index].clips[clip_index].visual;
                if let Some(value) = patch.position_x_milli { visual.position_x_milli = value; }
                if let Some(value) = patch.position_y_milli { visual.position_y_milli = value; }
                if let Some(value) = patch.scale_milli { visual.scale_milli = value; }
                if let Some(value) = patch.opacity_milli { visual.opacity_milli = value; }
                if let Some(value) = patch.rotation_milli_degrees { visual.rotation_milli_degrees = value; }
                if let Some(value) = patch.entrance_animation { visual.entrance_animation = value; }
                if let Some(value) = patch.exit_animation { visual.exit_animation = value; }
                if let Some(value) = patch.animation_duration_ticks { visual.animation_duration_ticks = value; }
            }
            EditOperation::SetTransitions { scope, transition } => {
                // Resolve every boundary before changing the candidate. The
                // outer apply_edit publishes one validated history transaction.
                for operation in self.plan_transition_edit(&scope, transition)? {
                    self.apply_edit_unchecked(operation)?;
                }
            }
            EditOperation::SetTransition {
                clip_id,
                mut transition,
            } => {
                let (track_index, clip_index) = self.clip_position(&clip_id)?;
                if self.tracks[track_index].kind != TrackKind::Screen
                    || clip_index + 1 >= self.tracks[track_index].clips.len()
                {
                    return Err(ProjectEditError::TransitionNotSupported);
                }
                if let Some(effect)=&mut transition {
                    let cut=self.video_transition_cuts(&self.tracks[track_index].id)?.into_iter().find(|cut|cut.from_clip_id==clip_id)
                        .ok_or(ProjectEditError::TransitionNotSupported)?;
                    effect.duration_ticks=self.bounded_transition_duration(effect.duration_ticks,cut.maximum_duration_ticks)
                        .ok_or(ProjectEditError::TransitionNotSupported)?;
                }
                self.tracks[track_index].clips[clip_index].transition_out = transition;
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
            EditOperation::SetTranscriptSegmentText {
                transcript_id,
                segment_id,
                text,
            } => self.set_transcript_segment_text(&transcript_id, &segment_id, &text)?,
            EditOperation::SetTranscriptWordText {
                transcript_id,
                word_id,
                text,
            } => {
                let text = text.trim();
                if text.is_empty() || text.len() > 512 || text.split_whitespace().count() != 1 {
                    return Err(ProjectEditError::InvalidTranscriptText);
                }
                let transcript = self
                    .transcripts
                    .iter_mut()
                    .find(|transcript| transcript.id == transcript_id)
                    .ok_or(ProjectEditError::TranscriptNotFound)?;
                let word = transcript
                    .segments
                    .iter_mut()
                    .flat_map(|segment| segment.words.iter_mut())
                    .find(|word| word.id == word_id)
                    .ok_or(ProjectEditError::TranscriptWordsNotFound)?;
                word.text = text.to_owned();
            }
            EditOperation::SetCaptionsEnabled { enabled } => {
                if enabled && self.transcripts.is_empty() {
                    return Err(ProjectEditError::TranscriptNotFound);
                }
                self.captions_enabled = enabled;
            }
            EditOperation::SetCaptionStyle { style } => self.caption_style = style,
            EditOperation::AddCaption {
                start_ticks,
                end_ticks,
                text,
            } => {
                self.add_caption(start_ticks, end_ticks, &text)?;
            }
            EditOperation::RemoveCaption { segment_id } => {
                self.remove_caption(&segment_id)?;
            }
            EditOperation::SetCaptionTiming { segment_id, start_ticks, end_ticks } => {
                self.set_caption_timing(&segment_id,start_ticks,end_ticks)?;
            }
            EditOperation::UpdateCaption { transcript_id,segment_id,text,start_ticks,end_ticks } => {
                self.set_transcript_segment_text(&transcript_id,&segment_id,&text)?;
                self.set_caption_timing(&segment_id,start_ticks,end_ticks)?;
            }
            EditOperation::SetScopedVideoAdjustment {scope,property,value} => {
                let mut settings=self.scoped_video_adjustments(&scope)?;
                settings.set(property,value);
                self.replace_scoped_video_adjustments(&scope,settings)?;
            }
            EditOperation::SetScopedVideoAdjustments {scope,settings} => self.replace_scoped_video_adjustments(&scope,settings)?,
            EditOperation::ResetScopedVideoAdjustments {scope} => self.replace_scoped_video_adjustments(&scope,VideoAdjustments::default())?,
            EditOperation::SetVideoAdjustment { property, value } => self.video_adjustments.set(property, value),
            EditOperation::ResetVideoAdjustments => self.video_adjustments = VideoAdjustments::default(),
            EditOperation::SetOutputCanvas { canvas } => self.output_canvas = canvas,
            EditOperation::SetCanvasAmbient { settings } => self.output_canvas.ambient = settings,
            EditOperation::PatchOutputCanvas { aspect, background_rgb, padding_percent } => {
                if let Some(aspect) = aspect { self.output_canvas.aspect = aspect; }
                if let Some(rgb) = background_rgb { self.output_canvas.background_rgb = rgb; }
                if let Some(padding) = padding_percent { self.output_canvas.padding_percent = padding; }
            }
            EditOperation::DeleteTranscriptWords {
                transcript_id,
                word_ids,
            } => {
                let linked = self.transcript_words_linked(&transcript_id, &word_ids)?;
                if linked {
                    let (start_ticks, end_ticks) =
                        self.transcript_word_range(&transcript_id, &word_ids)?;
                    self.delete_timeline_range(start_ticks, end_ticks)?;
                } else {
                    self.remove_unlinked_transcript_words(&transcript_id, &word_ids)?;
                }
            }
            EditOperation::DeleteRange {
                start_ticks,
                end_ticks,
            } => self.delete_timeline_range(start_ticks, end_ticks)?,
        }
        Ok(())
    }

    fn unique_track_id(&self, base: &str) -> String {
        (1u64..)
            .map(|sequence| format!("track-{base}-{sequence}"))
            .find(|candidate| self.tracks.iter().all(|track| track.id != *candidate))
            .expect("finite project cannot exhaust track IDs")
    }

    fn normalize_clip_effects(&mut self) {
        let minimum_transition_ticks = self.minimum_transition_ticks();
        for track in &mut self.tracks {
            for clip in &mut track.clips {
                if !matches!(clip.visual.entrance_animation, ElementAnimation::None)
                    || !matches!(clip.visual.exit_animation, ElementAnimation::None)
                {
                    clip.visual.animation_duration_ticks = clip
                        .visual
                        .animation_duration_ticks
                        .max(1)
                        .min(clip.duration_ticks);
                }
            }
            if track.kind != TrackKind::Screen {
                for clip in &mut track.clips {
                    clip.transition_out = None;
                }
                continue;
            }
            track.clips.sort_by_key(|clip| clip.timeline_start_ticks);
            for index in 0..track.clips.len() {
                let maximum = track
                    .clips
                    .get(index + 1)
                    .filter(|next| {
                        next.timeline_start_ticks
                            == track.clips[index]
                                .timeline_start_ticks
                                .saturating_add(track.clips[index].duration_ticks)
                    })
                    .map(|next| track.clips[index].duration_ticks.min(next.duration_ticks) / 2)
                    .unwrap_or(0);
                if let Some(transition) = &mut track.clips[index].transition_out {
                    if maximum < minimum_transition_ticks {
                        track.clips[index].transition_out = None;
                    } else {
                        transition.duration_ticks =
                            transition.duration_ticks.clamp(minimum_transition_ticks, maximum);
                    }
                }
            }
        }
    }

    fn unique_clip_id(&self, base: &str) -> String {
        (1u64..)
            .map(|sequence| format!("{base}-{sequence}"))
            .find(|candidate| {
                self.tracks
                    .iter()
                    .all(|track| track.clips.iter().all(|clip| clip.id != *candidate))
            })
            .expect("finite project cannot exhaust clip IDs")
    }

    fn add_caption(
        &mut self,
        start_ticks: u64,
        end_ticks: u64,
        text: &str,
    ) -> Result<(), ProjectEditError> {
        let tokens = text.split_whitespace().collect::<Vec<_>>();
        if start_ticks >= end_ticks
            || end_ticks > self.duration_ticks
            || text.len() > 1_000
            || tokens.is_empty()
            || tokens.len() > 80
            || tokens.iter().any(|token| token.len() > 512)
            || end_ticks - start_ticks < tokens.len() as u64
        {
            return Err(ProjectEditError::InvalidTranscriptText);
        }
        if self.transcripts.is_empty() {
            self.transcripts.push(TranscriptTrack {
                id: String::from("manual-captions"),
                language: String::from("und"),
                source_track_id: None,
                segments: Vec::new(),
            });
        }
        let transcript = &mut self.transcripts[0];
        if transcript
            .segments
            .iter()
            .any(|segment| start_ticks < segment.end_ticks && end_ticks > segment.start_ticks)
        {
            return Err(ProjectEditError::InvalidTranscriptText);
        }
        let segment_id = (1u64..)
            .map(|number| format!("caption-{number}"))
            .find(|id| {
                self.transcripts
                    .iter()
                    .all(|transcript| transcript.segments.iter().all(|segment| segment.id != *id))
            })
            .ok_or(ProjectEditError::InvalidTranscriptText)?;
        let duration = end_ticks - start_ticks;
        let count = tokens.len() as u64;
        let words = tokens
            .into_iter()
            .enumerate()
            .map(|(index, token)| {
                let index = index as u64;
                TranscriptWord {
                    id: format!("{segment_id}-word-{index}"),
                    text: token.to_owned(),
                    start_ticks: start_ticks
                        + (u128::from(duration) * u128::from(index) / u128::from(count)) as u64,
                    end_ticks: start_ticks
                        + (u128::from(duration) * u128::from(index + 1) / u128::from(count)) as u64,
                }
            })
            .collect();
        self.transcripts[0].segments.push(TranscriptSegment {
            id: segment_id,
            start_ticks,
            end_ticks,
            linked_media: false,
            words,
        });
        self.transcripts[0]
            .segments
            .sort_by_key(|segment| segment.start_ticks);
        self.captions_enabled = true;
        Ok(())
    }

    fn remove_caption(&mut self, segment_id: &str) -> Result<(), ProjectEditError> {
        let index = self.transcripts.iter().position(|t|t.segments.iter().any(|s|s.id==segment_id))
            .ok_or(ProjectEditError::TranscriptSegmentNotFound)?;
        let transcript = &mut self.transcripts[index];
        let before = transcript.segments.len();
        transcript
            .segments
            .retain(|segment| segment.id != segment_id);
        if transcript.segments.len() == before {
            return Err(ProjectEditError::TranscriptSegmentNotFound);
        }
        if transcript.segments.is_empty() {
            self.transcripts.remove(index);
            if self.transcripts.is_empty() { self.captions_enabled = false; }
        }
        Ok(())
    }

    fn set_caption_timing(&mut self,id:&str,start:u64,end:u64)->Result<(),ProjectEditError> {
        if start>=end || end>self.duration_ticks {return Err(ProjectEditError::InvalidTranscriptText);}
        let transcript=self.transcripts.iter_mut().find(|t|t.segments.iter().any(|s|s.id==id))
            .ok_or(ProjectEditError::TranscriptSegmentNotFound)?;
        if transcript.segments.iter().any(|s|s.id!=id && start<s.end_ticks && end>s.start_ticks) {
            return Err(ProjectEditError::InvalidTranscriptText);
        }
        let segment=transcript.segments.iter_mut().find(|s|s.id==id).unwrap();
        let old_start=segment.start_ticks;
        let old_duration=segment.end_ticks-old_start;
        let duration=end-start;
        let map=|v:u64| start+(((v-old_start) as u128 * duration as u128)/old_duration as u128) as u64;
        let mut words=segment.words.clone();
        for word in &mut words {
            word.start_ticks=map(word.start_ticks);word.end_ticks=map(word.end_ticks);
            if word.start_ticks>=word.end_ticks {return Err(ProjectEditError::InvalidTranscriptText);}
        }
        segment.start_ticks=start;segment.end_ticks=end;segment.words=words;
        segment.linked_media=false; // Caption timing never alters or cuts source media.
        transcript.segments.sort_by_key(|s|s.start_ticks);
        Ok(())
    }

    fn remove_unlinked_transcript_words(
        &mut self,
        transcript_id: &str,
        word_ids: &[String],
    ) -> Result<(), ProjectEditError> {
        self.transcript_word_range(transcript_id, word_ids)?;
        let selected = word_ids.iter().map(String::as_str).collect::<HashSet<_>>();
        let transcript = self
            .transcripts
            .iter_mut()
            .find(|track| track.id == transcript_id)
            .ok_or(ProjectEditError::TranscriptNotFound)?;
        for segment in &mut transcript.segments {
            segment
                .words
                .retain(|word| !selected.contains(word.id.as_str()));
            if let (Some(first), Some(last)) = (segment.words.first(), segment.words.last()) {
                segment.start_ticks = first.start_ticks;
                segment.end_ticks = last.end_ticks;
            }
        }
        transcript
            .segments
            .retain(|segment| !segment.words.is_empty());
        if transcript.segments.is_empty() {
            self.transcripts.retain(|track| track.id != transcript_id);
            self.captions_enabled = false;
        }
        Ok(())
    }

    fn transcript_words_linked(
        &self,
        transcript_id: &str,
        word_ids: &[String],
    ) -> Result<bool, ProjectEditError> {
        self.transcript_word_range(transcript_id, word_ids)?;
        let selected = word_ids.iter().map(String::as_str).collect::<HashSet<_>>();
        let transcript = self
            .transcripts
            .iter()
            .find(|track| track.id == transcript_id)
            .ok_or(ProjectEditError::TranscriptNotFound)?;
        let mut linked = None;
        for segment in &transcript.segments {
            if segment
                .words
                .iter()
                .any(|word| selected.contains(word.id.as_str()))
            {
                if linked.is_some_and(|previous| previous != segment.linked_media) {
                    return Err(ProjectEditError::TranscriptWordsNotContiguous);
                }
                linked = Some(segment.linked_media);
            }
        }
        linked.ok_or(ProjectEditError::TranscriptWordsNotFound)
    }

    fn set_transcript_segment_text(
        &mut self,
        transcript_id: &str,
        segment_id: &str,
        text: &str,
    ) -> Result<(), ProjectEditError> {
        let tokens = text.split_whitespace().collect::<Vec<_>>();
        if tokens.is_empty() || tokens.len() > 10_000 || text.len() > 100_000 {
            return Err(ProjectEditError::InvalidTranscriptText);
        }
        let transcript_index = self
            .transcripts
            .iter()
            .position(|transcript| transcript.id == transcript_id)
            .ok_or(ProjectEditError::TranscriptNotFound)?;
        let segment_index = self.transcripts[transcript_index]
            .segments
            .iter()
            .position(|segment| segment.id == segment_id)
            .ok_or(ProjectEditError::TranscriptSegmentNotFound)?;
        let segment = &self.transcripts[transcript_index].segments[segment_index];
        let segment_id = segment.id.clone();
        let segment_start = segment.start_ticks;
        let segment_end = segment.end_ticks;
        let duration = segment_end.saturating_sub(segment_start);
        if duration < tokens.len() as u64 {
            return Err(ProjectEditError::InvalidTranscriptText);
        }
        let existing = segment.words.clone();
        // Correcting the same number of words preserves model-reported timing.
        if tokens.len() == existing.len() {
            for (word, token) in self.transcripts[transcript_index].segments[segment_index].words.iter_mut().zip(tokens) {
                word.text = token.to_owned();
            }
            return Ok(());
        }
        let existing_ids = self.transcripts[transcript_index]
            .segments
            .iter()
            .flat_map(|segment| segment.words.iter().map(|word| word.id.as_str()))
            .collect::<HashSet<_>>();
        let total_weight = tokens
            .iter()
            .map(|token| token.chars().count().max(1) as u64)
            .sum::<u64>();
        let mut elapsed_weight = 0u64;
        let token_count = tokens.len();
        let mut words = Vec::with_capacity(token_count);
        for (index, token) in tokens.into_iter().enumerate() {
            let start_ticks = segment_start + duration * elapsed_weight / total_weight;
            elapsed_weight += token.chars().count().max(1) as u64;
            let end_ticks = if index + 1 == token_count {
                segment_end
            } else {
                segment_start + duration * elapsed_weight / total_weight
            };
            let id = existing
                .get(index)
                .map(|word| word.id.clone())
                .unwrap_or_else(|| {
                    (index + 1..)
                        .map(|sequence| format!("{segment_id}-word-{sequence}"))
                        .find(|candidate| !existing_ids.contains(candidate.as_str()))
                        .expect("finite transcript cannot exhaust word IDs")
                });
            words.push(TranscriptWord {
                id,
                text: token.to_owned(),
                start_ticks,
                end_ticks,
            });
        }
        self.transcripts[transcript_index].segments[segment_index].words = words;
        Ok(())
    }

    fn transcript_word_range(
        &self,
        transcript_id: &str,
        word_ids: &[String],
    ) -> Result<(u64, u64), ProjectEditError> {
        if word_ids.is_empty() {
            return Err(ProjectEditError::TranscriptWordsNotFound);
        }
        let requested = word_ids.iter().map(String::as_str).collect::<HashSet<_>>();
        if requested.len() != word_ids.len() {
            return Err(ProjectEditError::TranscriptWordsNotFound);
        }
        let transcript = self
            .transcripts
            .iter()
            .find(|transcript| transcript.id == transcript_id)
            .ok_or(ProjectEditError::TranscriptNotFound)?;
        let words = transcript
            .segments
            .iter()
            .flat_map(|segment| segment.words.iter())
            .collect::<Vec<_>>();
        let selected = words
            .iter()
            .enumerate()
            .filter(|(_, word)| requested.contains(word.id.as_str()))
            .collect::<Vec<_>>();
        if selected.len() != requested.len()
            || selected
                .windows(2)
                .any(|pair| pair[0].0.saturating_add(1) != pair[1].0)
        {
            return Err(ProjectEditError::TranscriptWordsNotContiguous);
        }
        let start_ticks = selected.first().unwrap().1.start_ticks;
        let end_ticks = selected.last().unwrap().1.end_ticks;
        if start_ticks >= end_ticks || end_ticks > self.duration_ticks {
            return Err(ProjectEditError::TranscriptWordsNotFound);
        }
        Ok((start_ticks, end_ticks))
    }

    fn delete_timeline_range(
        &mut self,
        start_ticks: u64,
        end_ticks: u64,
    ) -> Result<(), ProjectEditError> {
        let removed_ticks = end_ticks.saturating_sub(start_ticks);
        if start_ticks >= end_ticks
            || end_ticks > self.duration_ticks
            || removed_ticks >= self.duration_ticks
        {
            return Err(ProjectEditError::CannotDeleteEntireTimeline);
        }
        let mut clip_ids = self
            .tracks
            .iter()
            .flat_map(|track| track.clips.iter().map(|clip| clip.id.clone()))
            .collect::<HashSet<_>>();
        for track in &mut self.tracks {
            let mut next = Vec::with_capacity(track.clips.len() + 1);
            for clip in track.clips.drain(..) {
                let clip_end = clip
                    .timeline_start_ticks
                    .checked_add(clip.duration_ticks)
                    .ok_or(ProjectEditError::ArithmeticOverflow)?;
                if clip_end <= start_ticks {
                    next.push(clip);
                } else if clip.timeline_start_ticks >= end_ticks {
                    let mut shifted = clip;
                    shifted.timeline_start_ticks -= removed_ticks;
                    next.push(shifted);
                } else if clip.timeline_start_ticks < start_ticks && clip_end > end_ticks {
                    let mut left = clip.clone();
                    left.duration_ticks = start_ticks - clip.timeline_start_ticks;
                    left.source_duration_ticks = Some(clip.source_offset_at(left.duration_ticks));
                    let mut right = clip;
                    right.id = (1u64..)
                        .map(|sequence| format!("{}-cut-{sequence}", right.id))
                        .find(|candidate| clip_ids.insert(candidate.clone()))
                        .expect("finite project cannot exhaust clip IDs");
                    if let Some(settings)=self.clip_video_adjustments.get(&left.id).copied(){self.clip_video_adjustments.insert(right.id.clone(),settings);}
                    let removed_source =
                        right.source_offset_at(end_ticks - right.timeline_start_ticks);
                    right.source_duration_ticks =
                        Some(right.source_duration_ticks().saturating_sub(removed_source));
                    right.source_start_ticks = right
                        .source_start_ticks
                        .checked_add(removed_source)
                        .ok_or(ProjectEditError::ArithmeticOverflow)?;
                    right.timeline_start_ticks = start_ticks;
                    right.duration_ticks = clip_end - end_ticks;
                    next.push(left);
                    next.push(right);
                } else if clip.timeline_start_ticks < start_ticks {
                    let mut trimmed = clip;
                    let duration = start_ticks - trimmed.timeline_start_ticks;
                    trimmed.source_duration_ticks = Some(trimmed.source_offset_at(duration));
                    trimmed.duration_ticks = duration;
                    next.push(trimmed);
                } else if clip_end > end_ticks {
                    let mut trimmed = clip;
                    let removed_source =
                        trimmed.source_offset_at(end_ticks - trimmed.timeline_start_ticks);
                    trimmed.source_duration_ticks = Some(
                        trimmed
                            .source_duration_ticks()
                            .saturating_sub(removed_source),
                    );
                    trimmed.source_start_ticks = trimmed
                        .source_start_ticks
                        .checked_add(removed_source)
                        .ok_or(ProjectEditError::ArithmeticOverflow)?;
                    trimmed.timeline_start_ticks = start_ticks;
                    trimmed.duration_ticks = clip_end - end_ticks;
                    next.push(trimmed);
                }
            }
            track.clips = next;
        }
        for transcript in &mut self.transcripts {
            for segment in &mut transcript.segments {
                segment.words.retain_mut(|word| {
                    if word.end_ticks <= start_ticks {
                        true
                    } else if word.start_ticks >= end_ticks {
                        word.start_ticks -= removed_ticks;
                        word.end_ticks -= removed_ticks;
                        true
                    } else {
                        false
                    }
                });
                if let (Some(first), Some(last)) = (segment.words.first(), segment.words.last()) {
                    segment.start_ticks = first.start_ticks;
                    segment.end_ticks = last.end_ticks;
                }
            }
            transcript
                .segments
                .retain(|segment| !segment.words.is_empty());
        }
        // Recorded pointer/zoom metadata is source-clock data. The surviving
        // screen clips project it into the new timeline; changing the source
        // timestamps here would desynchronize later edits and speed changes.
        if self.recording_source_asset_id.is_none() {
            self.interactions.retain_mut(|event| {
                if event.at_ticks < start_ticks {
                    true
                } else if event.at_ticks >= end_ticks {
                    event.at_ticks -= removed_ticks;
                    true
                } else {
                    false
                }
            });
        }
        self.duration_ticks -= removed_ticks;
        if self.recording_source_asset_id.is_none()
            && let Some(plan) = self.auto_zoom.take()
        {
            self.auto_zoom =
                AutoZoomPlan::generate(plan.settings, &self.interactions, self.duration_ticks);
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

fn remap_speed_tick(
    tick: u64,
    start: u64,
    end: u64,
    new_duration: u64,
    delta: i64,
) -> Result<u64, ProjectEditError> {
    if tick <= start {
        Ok(tick)
    } else if tick >= end {
        add_signed(tick, delta)
    } else {
        let offset = u128::from(tick - start) * u128::from(new_duration) / u128::from(end - start);
        start
            .checked_add(u64::try_from(offset).map_err(|_| ProjectEditError::ArithmeticOverflow)?)
            .ok_or(ProjectEditError::ArithmeticOverflow)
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
    AudioTrackRequired,
    AudioTrackOccupied,
    AudioStartsAfterVideo,
    ElementTrackRequired,
    ElementTrackOccupied,
    AssetNotFound,
    ClipNotFound,
    TrackNotFound,
    SplitOutsideClip,
    EditOutsideBounds,
    ArithmeticOverflow,
    AdjustmentNotSupported,
    SpeedNotSupported,
    TransitionNotSupported,
    TranscriptNotFound,
    TranscriptSegmentNotFound,
    TranscriptWordsNotFound,
    TranscriptWordsNotContiguous,
    InvalidTranscriptText,
    CannotDeleteEntireTimeline,
    InvalidResult(ProjectValidationError),
}

impl std::fmt::Display for ProjectEditError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AudioTrackRequired => formatter.write_str("imported audio can only move between imported audio tracks"),
            Self::AudioTrackOccupied => formatter.write_str("there is not enough empty space in that audio track"),
            Self::AudioStartsAfterVideo => formatter.write_str("this audio starts after the video ends; move it earlier or delete it"),
            Self::ElementTrackRequired => formatter.write_str("elements can only move between element tracks"),
            Self::ElementTrackOccupied => formatter.write_str("there is not enough empty space in that element track"),
            Self::AssetNotFound => formatter.write_str("selected media no longer exists"),
            Self::ClipNotFound => formatter.write_str("selected clip no longer exists"),
            Self::TrackNotFound => formatter.write_str("selected track no longer exists"),
            Self::SplitOutsideClip => formatter
                .write_str("move the playhead between the clip start and end before splitting"),
            Self::EditOutsideBounds => formatter.write_str("edit would move outside the source"),
            Self::ArithmeticOverflow => formatter.write_str("edit timing is too large"),
            Self::AdjustmentNotSupported => {
                formatter.write_str("that adjustment is not supported by this clip type")
            }
            Self::SpeedNotSupported => {
                formatter.write_str("select a video clip and choose 0.25×, 0.5×, 1×, 2×, or 3×")
            }
            Self::TransitionNotSupported => {
                formatter.write_str("select a screen clip that has another clip after it")
            }
            Self::TranscriptNotFound => formatter.write_str("transcript no longer exists"),
            Self::TranscriptSegmentNotFound => {
                formatter.write_str("transcript sentence no longer exists")
            }
            Self::TranscriptWordsNotFound => {
                formatter.write_str("selected transcript words no longer exist")
            }
            Self::TranscriptWordsNotContiguous => {
                formatter.write_str("select adjacent transcript words to remove media")
            }
            Self::InvalidTranscriptText => {
                formatter.write_str("transcript sentence must contain valid text")
            }
            Self::CannotDeleteEntireTimeline => {
                formatter.write_str("a transcript edit cannot delete the entire recording")
            }
            Self::InvalidResult(error) => write!(formatter, "edit is not valid: {error}"),
        }
    }
}

impl std::error::Error for ProjectEditError {}
