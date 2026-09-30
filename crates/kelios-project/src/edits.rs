use super::*;

impl ProjectManifest {
    /// Applies one non-destructive edit transactionally. The manifest is only
    /// replaced after the complete result passes project validation.
    pub fn apply_edit(&mut self, operation: EditOperation) -> Result<(), ProjectEditError> {
        let sync_recording_sidecars = self.edit_changes_screen_timing(&operation);
        let mut edited = self.clone();
        edited.apply_edit_unchecked(operation)?;
        if sync_recording_sidecars {
            edited.sync_recording_sidecars();
        }
        edited.normalize_clip_effects();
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
            | EditOperation::DeleteClip { clip_id } => self
                .clip_position(clip_id)
                .is_ok_and(|(track, _)| self.tracks[track].kind == TrackKind::Screen),
            EditOperation::StitchTrack { track_id } => self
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
            track.clips = source_clips
                .iter()
                .filter_map(|screen_clip| {
                    let available = asset_duration.saturating_sub(screen_clip.source_start_ticks);
                    let duration_ticks = screen_clip.duration_ticks.min(available);
                    if duration_ticks == 0 {
                        return None;
                    }
                    let mut linked = previous
                        .iter()
                        .find(|clip| {
                            let end = clip.source_start_ticks.saturating_add(clip.duration_ticks);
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

    fn apply_edit_unchecked(&mut self, operation: EditOperation) -> Result<(), ProjectEditError> {
        match operation {
            EditOperation::TrimStart {
                clip_id,
                delta_ticks,
            } => {
                let is_static_image = self.clip_asset_kind(&clip_id)? == AssetKind::Image;
                let clip = self.clip_mut(&clip_id)?;
                clip.timeline_start_ticks = add_signed(clip.timeline_start_ticks, delta_ticks)?;
                if !is_static_image {
                    clip.source_start_ticks = add_signed(clip.source_start_ticks, delta_ticks)?;
                }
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
                let mut right = original.clone();
                right.id = self.unique_split_id(&original.id);
                right.timeline_start_ticks = timeline_ticks;
                right.source_start_ticks = original
                    .source_start_ticks
                    .checked_add(left_duration)
                    .ok_or(ProjectEditError::ArithmeticOverflow)?;
                right.duration_ticks = right_duration;
                self.tracks[track_index].clips[clip_index].duration_ticks = left_duration;
                self.tracks[track_index].clips[clip_index].transition_out = None;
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
            EditOperation::SetAudioFades {
                clip_id,
                fade_in_ticks,
                fade_out_ticks,
            } => {
                if self.clip_asset_kind(&clip_id)? != AssetKind::Audio {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let audio = &mut self.clip_mut(&clip_id)?.audio;
                audio.fade_in_ticks = fade_in_ticks;
                audio.fade_out_ticks = fade_out_ticks;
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
                let track_index =
                    if let Some(index) = self.tracks.iter().position(|track| track.kind == kind) {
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
                let available_ticks = self.duration_ticks.saturating_sub(timeline_start_ticks);
                if available_ticks == 0 {
                    return Err(ProjectEditError::EditOutsideBounds);
                }
                let duration_ticks = asset.duration_ticks.min(available_ticks).max(1);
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
                self.duration_ticks = timeline_start_ticks
                    .checked_add(duration_ticks)
                    .ok_or(ProjectEditError::ArithmeticOverflow)?;
                let clip_id = self.unique_clip_id(&format!("clip-{}", asset.id));
                self.tracks[track_index].clips.push(TimelineClip {
                    id: clip_id,
                    asset_id,
                    timeline_start_ticks,
                    source_start_ticks: 0,
                    duration_ticks,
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
            EditOperation::SetTransition {
                clip_id,
                transition,
            } => {
                let (track_index, clip_index) = self.clip_position(&clip_id)?;
                if self.tracks[track_index].kind != TrackKind::Screen
                    || clip_index + 1 >= self.tracks[track_index].clips.len()
                {
                    return Err(ProjectEditError::TransitionNotSupported);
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
            EditOperation::DeleteTranscriptWords {
                transcript_id,
                word_ids,
            } => {
                let (start_ticks, end_ticks) =
                    self.transcript_word_range(&transcript_id, &word_ids)?;
                self.delete_timeline_range(start_ticks, end_ticks)?;
            }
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
                    if maximum < 50_000 {
                        track.clips[index].transition_out = None;
                    } else {
                        transition.duration_ticks =
                            transition.duration_ticks.clamp(50_000, maximum);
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
        if removed_ticks == 0 || removed_ticks >= self.duration_ticks {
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
                    let mut right = clip;
                    right.id = (1u64..)
                        .map(|sequence| format!("{}-cut-{sequence}", right.id))
                        .find(|candidate| clip_ids.insert(candidate.clone()))
                        .expect("finite project cannot exhaust clip IDs");
                    right.source_start_ticks = right
                        .source_start_ticks
                        .checked_add(end_ticks - right.timeline_start_ticks)
                        .ok_or(ProjectEditError::ArithmeticOverflow)?;
                    right.timeline_start_ticks = start_ticks;
                    right.duration_ticks = clip_end - end_ticks;
                    next.push(left);
                    next.push(right);
                } else if clip.timeline_start_ticks < start_ticks {
                    let mut trimmed = clip;
                    trimmed.duration_ticks = start_ticks - trimmed.timeline_start_ticks;
                    next.push(trimmed);
                } else if clip_end > end_ticks {
                    let mut trimmed = clip;
                    let removed_source = end_ticks - trimmed.timeline_start_ticks;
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
        self.duration_ticks -= removed_ticks;
        if let Some(plan) = self.auto_zoom.take() {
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
    AssetNotFound,
    ClipNotFound,
    TrackNotFound,
    SplitOutsideClip,
    EditOutsideBounds,
    ArithmeticOverflow,
    AdjustmentNotSupported,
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
