use super::*;

impl ProjectManifest {
    pub(super) fn delete_timeline_range(
        &mut self,
        start_ticks: u64,
        end_ticks: u64,
    ) -> Result<(), ProjectEditError> {
        self.delete_timeline_range_impl(start_ticks, end_ticks, false)
    }

    /// Removing a video hold is not a user-requested deletion across all lanes.
    pub(super) fn delete_transition_interval(
        &mut self,
        start_ticks: u64,
        end_ticks: u64,
    ) -> Result<(), ProjectEditError> {
        self.delete_timeline_range_impl(start_ticks, end_ticks, true)
    }

    fn delete_timeline_range_impl(
        &mut self,
        start_ticks: u64,
        end_ticks: u64,
        transition_only: bool,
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
            if transition_only && !transitions::follows_video_transition(track.kind) {
                continue;
            }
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
                    if let Some(settings) = self.clip_video_adjustments.get(&left.id).copied() {
                        self.clip_video_adjustments
                            .insert(right.id.clone(), settings);
                    }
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
                if transition_only {
                    // Closing an old video hold is not deletion of caption
                    // content. Independent/manual cues retain their own clock.
                    if segment.linked_media {
                        let map = |tick: u64| {
                            tick.saturating_sub(tick.min(end_ticks).saturating_sub(start_ticks))
                        };
                        segment.start_ticks = map(segment.start_ticks);
                        segment.end_ticks =
                            map(segment.end_ticks).max(segment.start_ticks.saturating_add(1));
                        for word in &mut segment.words {
                            word.start_ticks = map(word.start_ticks);
                            word.end_ticks =
                                map(word.end_ticks).max(word.start_ticks.saturating_add(1));
                        }
                    }
                    continue;
                }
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
            if !transition_only {
                transcript
                    .segments
                    .retain(|segment| !segment.words.is_empty());
            }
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

    /// Called only by the exhaustive internal edit dispatcher.
    pub(super) fn apply_ranges_edit(
        &mut self,
        operation: EditOperation,
    ) -> Result<(), ProjectEditError> {
        match operation {
            EditOperation::DeleteRange {
                start_ticks,
                end_ticks,
            } => self.delete_timeline_range(start_ticks, end_ticks)?,
            _ => return Err(ProjectEditError::AdjustmentNotSupported),
        }
        Ok(())
    }
}
