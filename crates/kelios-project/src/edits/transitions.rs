use super::*;

impl ProjectManifest {
    pub(super) fn set_clip_transition(
        &mut self,
        id: &str,
        mut effect: Option<ClipTransition>,
    ) -> Result<(), ProjectEditError> {
        let (track, index) = self.clip_position(id)?;
        if self.tracks[track].kind != TrackKind::Screen {
            return Err(ProjectEditError::TransitionNotSupported);
        }
        let cut = self
            .video_transition_cuts(&self.tracks[track].id)?
            .into_iter()
            .find(|cut| cut.from_clip_id == id)
            .ok_or(ProjectEditError::TransitionNotSupported)?;
        if let Some(effect) = &mut effect {
            let maximum = if effect.inserted {
                u64::from(self.timebase.ticks_per_second) * 10
            } else {
                cut.maximum_duration_ticks
            };
            effect.duration_ticks = self
                .bounded_transition_duration(effect.duration_ticks, maximum)
                .ok_or(ProjectEditError::TransitionNotSupported)?;
        }
        let old = self.tracks[track].clips[index]
            .transition_out
            .filter(|effect| effect.inserted)
            .map_or(0, |effect| effect.duration_ticks);
        let new = effect
            .filter(|effect| effect.inserted)
            .map_or(0, |effect| effect.duration_ticks);
        let at = self.tracks[track].clips[index]
            .timeline_start_ticks
            .checked_add(self.tracks[track].clips[index].duration_ticks)
            .ok_or(ProjectEditError::ArithmeticOverflow)?;
        if old != new {
            self.tracks[track].clips[index].transition_out = None;
            if old > 0 {
                self.delete_timeline_range(
                    at,
                    at.checked_add(old)
                        .ok_or(ProjectEditError::ArithmeticOverflow)?,
                )?;
            }
            if new > 0 {
                self.insert_transition_interval(at, new)?;
            }
        }
        let (track, index) = self.clip_position(id)?;
        self.tracks[track].clips[index].transition_out = effect;
        Ok(())
    }

    /// Pause every placed media lane at the edit point without stretching audio
    /// or reading source frames outside the user's retained ranges.
    fn insert_transition_interval(
        &mut self,
        at: u64,
        duration: u64,
    ) -> Result<(), ProjectEditError> {
        let crossing = self
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .filter(|clip| {
                clip.timeline_start_ticks < at
                    && clip
                        .timeline_start_ticks
                        .saturating_add(clip.duration_ticks)
                        > at
            })
            .map(|clip| clip.id.clone())
            .collect::<Vec<_>>();
        for id in crossing {
            let right = self.unique_split_id(&id);
            let voice = self.caption_voice_clip_ids.contains(&id);
            self.apply_edit_unchecked(EditOperation::Split {
                clip_id: id.clone(),
                timeline_ticks: at,
            })?;
            if voice {
                self.caption_voice_clip_ids.push(right.clone());
            }
            if let Some(settings) = self.clip_video_adjustments.get(&id).copied() {
                self.clip_video_adjustments.insert(right, settings);
            }
        }
        for track in &mut self.tracks {
            for clip in &mut track.clips {
                if clip.timeline_start_ticks >= at {
                    clip.timeline_start_ticks = clip
                        .timeline_start_ticks
                        .checked_add(duration)
                        .ok_or(ProjectEditError::ArithmeticOverflow)?;
                }
            }
        }
        let shift = |tick: u64| {
            tick.checked_add(duration)
                .ok_or(ProjectEditError::ArithmeticOverflow)
        };
        for transcript in &mut self.transcripts {
            for segment in &mut transcript.segments {
                if segment.start_ticks >= at {
                    segment.start_ticks = shift(segment.start_ticks)?;
                }
                if segment.end_ticks > at {
                    segment.end_ticks = shift(segment.end_ticks)?;
                }
                for word in &mut segment.words {
                    if word.start_ticks >= at {
                        word.start_ticks = shift(word.start_ticks)?;
                    }
                    if word.end_ticks > at {
                        word.end_ticks = shift(word.end_ticks)?;
                    }
                }
            }
        }
        for zoom in &mut self.zoom_overrides {
            if zoom.start_ticks >= at {
                zoom.start_ticks = shift(zoom.start_ticks)?;
            }
            if zoom.end_ticks > at {
                zoom.end_ticks = shift(zoom.end_ticks)?;
            }
        }
        if self.recording_source_asset_id.is_none() {
            for event in &mut self.interactions {
                if event.at_ticks >= at {
                    event.at_ticks = shift(event.at_ticks)?;
                }
            }
            if let Some(plan) = self.auto_zoom.take() {
                self.auto_zoom = AutoZoomPlan::generate(
                    plan.settings,
                    &self.interactions,
                    shift(self.duration_ticks)?,
                );
            }
        }
        self.duration_ticks = shift(self.duration_ticks)?;
        Ok(())
    }
}
