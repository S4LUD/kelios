use super::*;

impl ProjectManifest {
    pub(super) fn retime_track_transitions(
        &mut self,
        transitions: Vec<(String, ClipTransition, u16)>,
        speed_milli: u16,
    ) -> Result<(), ProjectEditError> {
        for (id, mut effect, previous_speed) in transitions {
            let base = effect.speed_base_duration_ticks.unwrap_or(
                u64::try_from(
                    (u128::from(effect.duration_ticks) * u128::from(previous_speed) + 500) / 1000,
                )
                .map_err(|_| ProjectEditError::ArithmeticOverflow)?,
            );
            let requested = u64::try_from(
                (u128::from(base) * 1000 + u128::from(speed_milli) / 2) / u128::from(speed_milli),
            )
            .map_err(|_| ProjectEditError::ArithmeticOverflow)?;
            let (track, index) = self.clip_position(&id)?;
            let clip = &self.tracks[track].clips[index];
            let maximum = if effect.inserted {
                u64::from(self.timebase.ticks_per_second) * 10
            } else {
                self.tracks[track]
                    .clips
                    .get(index + 1)
                    .map_or(0, |next| clip.duration_ticks.min(next.duration_ticks) / 2)
            };
            let Some(duration) = self.bounded_transition_duration(requested.max(1), maximum) else {
                // Legacy overlaps can become too short at the new clip speed.
                self.tracks[track].clips[index].transition_out = None;
                continue;
            };
            let at = clip
                .timeline_start_ticks
                .checked_add(clip.duration_ticks)
                .ok_or(ProjectEditError::ArithmeticOverflow)?;
            if effect.inserted && duration != effect.duration_ticks {
                self.retime_transition_interval(at, effect.duration_ticks, duration)?;
            }
            effect.duration_ticks = duration;
            effect.speed_base_duration_ticks = Some(base);
            self.tracks[track].clips[index].transition_out = Some(effect);
        }
        Ok(())
    }

    /// Resize the existing held interval, rather than deleting/reinserting it.
    /// Content placed inside it is remapped, never removed or split again.
    fn retime_transition_interval(
        &mut self,
        at: u64,
        old: u64,
        new: u64,
    ) -> Result<(), ProjectEditError> {
        let end = at
            .checked_add(old)
            .ok_or(ProjectEditError::ArithmeticOverflow)?;
        let delta = i64::try_from(new)
            .ok()
            .and_then(|new| i64::try_from(old).ok().and_then(|old| new.checked_sub(old)))
            .ok_or(ProjectEditError::ArithmeticOverflow)?;
        let map = |tick| remap_speed_tick(tick, at, end, new, delta);
        for track in &mut self.tracks {
            // Whole-track speed separately retimes independent content from its
            // original snapshot. Resizing just the hold must not touch it here.
            if !transitions::follows_video_transition(track.kind) {
                continue;
            }
            for clip in &mut track.clips {
                let old_end = clip
                    .timeline_start_ticks
                    .checked_add(clip.duration_ticks)
                    .ok_or(ProjectEditError::ArithmeticOverflow)?;
                if old_end <= at {
                    continue;
                }
                let source = clip.source_duration_ticks();
                let start = map(clip.timeline_start_ticks)?;
                let duration = map(old_end)?.saturating_sub(start).max(1);
                clip.timeline_start_ticks = start;
                if duration != clip.duration_ticks {
                    clip.source_duration_ticks = Some(source);
                    clip.duration_ticks = duration;
                    clip.audio.fade_in_ticks = clip.audio.fade_in_ticks.min(duration);
                    clip.audio.fade_out_ticks = clip
                        .audio
                        .fade_out_ticks
                        .min(duration - clip.audio.fade_in_ticks);
                }
            }
        }
        for transcript in &mut self.transcripts {
            for segment in &mut transcript.segments {
                segment.start_ticks = map(segment.start_ticks)?;
                segment.end_ticks =
                    map(segment.end_ticks)?.max(segment.start_ticks.saturating_add(1));
                for word in &mut segment.words {
                    word.start_ticks = map(word.start_ticks)?;
                    word.end_ticks = map(word.end_ticks)?.max(word.start_ticks.saturating_add(1));
                }
            }
        }
        for zoom in &mut self.zoom_overrides {
            zoom.start_ticks = map(zoom.start_ticks)?;
            zoom.end_ticks = map(zoom.end_ticks)?.max(zoom.start_ticks.saturating_add(1));
        }
        self.duration_ticks = add_signed(self.duration_ticks, delta)?;
        if self.recording_source_asset_id.is_none() {
            for event in &mut self.interactions {
                event.at_ticks = map(event.at_ticks)?;
            }
            if let Some(plan) = self.auto_zoom.take() {
                self.auto_zoom =
                    AutoZoomPlan::generate(plan.settings, &self.interactions, self.duration_ticks);
            }
        }
        Ok(())
    }
}
