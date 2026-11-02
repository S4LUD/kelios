use super::*;

impl ProjectManifest {
    /// Absolute placement from existing caption endpoints, with optional rolling
    /// neighbor edges. Does not ripple, delete clips, or alter captions/audio.
    pub(super) fn fit_media_to_captions(
        &mut self,
        clip_id: &str,
        transcript_id: &str,
        first_id: &str,
        last_id: Option<&str>,
        adjust_neighbors: bool,
    ) -> Result<(), ProjectEditError> {
        let transcript = self
            .transcripts
            .iter()
            .find(|t| t.id == transcript_id)
            .ok_or(ProjectEditError::TranscriptNotFound)?;
        let first = transcript
            .segments
            .iter()
            .find(|s| s.id == first_id)
            .ok_or(ProjectEditError::TranscriptSegmentNotFound)?;
        let last = transcript
            .segments
            .iter()
            .find(|s| s.id == last_id.unwrap_or(first_id))
            .ok_or(ProjectEditError::TranscriptSegmentNotFound)?;
        let (start, end) = (first.start_ticks, last.end_ticks);
        if first.start_ticks > last.start_ticks || start >= end || end > self.duration_ticks {
            return Err(ProjectEditError::CaptionFitRange);
        }
        let (track_index, target_index) = self.clip_position(clip_id)?;
        let track = &self.tracks[track_index];
        if !matches!(track.kind, TrackKind::Screen | TrackKind::Media)
            || self.clip_asset_kind(clip_id)? != AssetKind::Image
        {
            return Err(ProjectEditError::CaptionFitRequiresImage);
        }
        let original = &track.clips[target_index];
        let mut changes = Vec::new();
        if original.timeline_start_ticks != start || original.duration_ticks != end - start {
            let mut target = original.clone();
            target.timeline_start_ticks = start;
            target.duration_ticks = end - start;
            changes.push((target_index, target));
        }
        for (index, clip) in track
            .clips
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != target_index)
        {
            let finish = clip
                .timeline_start_ticks
                .checked_add(clip.duration_ticks)
                .ok_or(ProjectEditError::ArithmeticOverflow)?;
            // Half-open spans: touching edges are adjacent, never overlap.
            if clip.timeline_start_ticks >= end || finish <= start {
                continue;
            }
            if !adjust_neighbors {
                return Err(ProjectEditError::CaptionFitOverlap);
            }
            if clip.timeline_start_ticks >= start && finish <= end
                || clip.timeline_start_ticks < start && finish > end
            {
                return Err(ProjectEditError::CaptionFitWouldRemoveClip);
            }
            let mut neighbor = clip.clone();
            let removed = if clip.timeline_start_ticks < start {
                finish - start
            } else {
                end - clip.timeline_start_ticks
            };
            let source_removed = clip.source_offset_at(removed);
            if clip.timeline_start_ticks >= start {
                neighbor.timeline_start_ticks = end;
                if self.clip_asset_kind(&clip.id)? != AssetKind::Image {
                    neighbor.source_start_ticks = neighbor
                        .source_start_ticks
                        .checked_add(source_removed)
                        .ok_or(ProjectEditError::ArithmeticOverflow)?;
                }
            }
            neighbor.duration_ticks -= removed;
            neighbor.source_duration_ticks =
                Some(clip.source_duration_ticks().saturating_sub(source_removed));
            neighbor.audio.fade_in_ticks =
                neighbor.audio.fade_in_ticks.min(neighbor.duration_ticks);
            neighbor.audio.fade_out_ticks = neighbor.audio.fade_out_ticks.min(
                neighbor
                    .duration_ticks
                    .saturating_sub(neighbor.audio.fade_in_ticks),
            );
            changes.push((index, neighbor));
        }
        if changes.iter().any(|(_, clip)| {
            self.linked_clips
                .iter()
                .any(|group| group.contains(&clip.id))
        }) {
            return Err(ProjectEditError::CaptionFitLinked);
        }
        for (index, clip) in changes {
            self.tracks[track_index].clips[index] = clip;
        }
        Ok(())
    }
}
