use super::*;

#[derive(Clone)]
struct Item {
    id: String,
    lane: String,
    start: u64,
    end: u64,
    clip: Option<TimelineClip>,
}

impl ProjectManifest {
    /// Remove the complete selection in one candidate, without packing gaps or
    /// validating intermediate states where only part of a linked group is gone.
    pub(crate) fn delete_selection(&mut self, ids:&[String])->Result<(),ProjectEditError> {
        let available=self.selectable_timeline_ids().into_iter().collect::<HashSet<_>>();
        if ids.is_empty() || ids.len()>512 || ids.iter().collect::<HashSet<_>>().len()!=ids.len()
            || ids.iter().any(|id|!available.contains(id)) {return Err(ProjectEditError::ClipNotFound);}
        let expanded=self.expand_linked_ids(ids);
        if expanded.len()>512 {return Err(ProjectEditError::EditOutsideBounds);}
        let selected=expanded.iter().collect::<HashSet<_>>();
        for track in &mut self.tracks {track.clips.retain(|clip|!selected.contains(&clip.id));}
        for transcript in &mut self.transcripts {
            transcript.segments.retain(|segment|!selected.contains(&format!("caption-segment:{}",segment.id)));
        }
        self.transcripts.retain(|track|!track.segments.is_empty());
        if self.transcripts.is_empty() {self.captions_enabled=false;}
        Ok(())
    }
    fn selection_ripple_screen(&self, ids:&[String], mode:SelectionTransform) -> Option<String> {
        if mode!=SelectionTransform::TrimEnd {return None;}
        let mut clips=self.tracks.iter().filter(|track|track.kind==TrackKind::Screen)
            .flat_map(|track|&track.clips).filter(|clip|ids.contains(&clip.id));
        let clip=clips.next()?;
        if clips.next().is_some() {return None;}
        (self.clips_are_linked(&[clip.id.clone()]) || self.assets.iter().any(|asset|asset.id==clip.asset_id && asset.kind==AssetKind::Image))
            .then(||clip.id.clone())
    }
    fn selection_items(&self) -> Vec<Item> {
        let mut items = Vec::new();
        for track in &self.tracks {
            if !matches!(track.kind, TrackKind::Screen | TrackKind::Media | TrackKind::Stickers | TrackKind::Audio) {
                continue;
            }
            for clip in &track.clips {
                items.push(Item {
                    id: clip.id.clone(),
                    lane: format!("clip:{}", track.id),
                    start: clip.timeline_start_ticks,
                    end: clip
                        .timeline_start_ticks
                        .saturating_add(clip.duration_ticks),
                    clip: Some(clip.clone()),
                });
            }
        }
        for track in &self.transcripts {
            for segment in &track.segments {
                items.push(Item {
                    id: format!("caption-segment:{}", segment.id),
                    lane: format!("caption:{}", track.id),
                    start: segment.start_ticks,
                    end: segment.end_ticks,
                    clip: None,
                });
            }
        }
        items
    }

    pub fn selectable_timeline_ids(&self) -> Vec<String> {
        self.selection_items()
            .into_iter()
            .map(|item| item.id)
            .collect()
    }

    /// Intersection of every selected clip's legal displacement. Neighbor
    /// constraints prevent jumping through occupied space even on a large drag.
    pub fn selection_delta_bounds(
        &self,
        ids: &[String],
        mode: SelectionTransform,
    ) -> Result<(i64, i64), ProjectEditError> {
        if ids.is_empty() || ids.len() > 512 {
            return Err(ProjectEditError::EditOutsideBounds);
        }
        let selected = ids.iter().collect::<HashSet<_>>();
        if selected.len() != ids.len() {
            return Err(ProjectEditError::EditOutsideBounds);
        }
        let items = self.selection_items();
        let ripple_screen=self.selection_ripple_screen(ids,mode);
        let ripple_ids=ripple_screen.as_ref().and_then(|id|items.iter().find(|item|&item.id==id)).map(|root| {
            let later=self.tracks.iter().filter(|track|track.kind==TrackKind::Screen).flat_map(|track|&track.clips)
                .filter(|clip|clip.timeline_start_ticks>=root.end).map(|clip|clip.id.clone()).collect::<Vec<_>>();
            self.expand_linked_ids(&later)
        }).unwrap_or_default();
        if !ids.iter().all(|id| items.iter().any(|item| &item.id == id)) {
            return Err(ProjectEditError::ClipNotFound);
        }
        let mut lower = i128::from(i64::MIN);
        let mut upper = i128::from(i64::MAX);
        let frame = (u64::from(self.timebase.ticks_per_second)
            * u64::from(self.frame_rate.denominator.max(1))
            / u64::from(self.frame_rate.numerator.max(1)))
        .max(1);
        for item in items.iter().filter(|item| selected.contains(&item.id)) {
            let mut minimum = if item.clip.is_none() {
                (u64::from(self.timebase.ticks_per_second) / 10).max(1)
            } else {
                frame
            }
            .min(item.end - item.start);
            if let Some(id) = item.id.strip_prefix("caption-segment:") {
                if let Some(segment) = self
                    .transcripts
                    .iter()
                    .flat_map(|t| &t.segments)
                    .find(|s| s.id == id)
                {
                    for word in &segment.words {
                        let word_len = word.end_ticks.saturating_sub(word.start_ticks).max(1);
                        minimum = minimum.max((item.end - item.start).div_ceil(word_len));
                    }
                }
            }
            match mode {
                SelectionTransform::Move => {
                    lower = lower.max(-i128::from(item.start));
                    upper = upper.min(i128::from(u64::MAX) - i128::from(item.end));
                }
                SelectionTransform::TrimStart => {
                    lower = lower.max(-i128::from(item.start));
                    upper = upper.min(i128::from(item.end - item.start - minimum));
                }
                SelectionTransform::TrimEnd => {
                    lower = lower.max(-i128::from(item.end - item.start - minimum));
                    upper = upper.min(i128::from(u64::MAX) - i128::from(item.end));
                }
            }
            if let Some(clip) = &item.clip {
                let asset = self
                    .assets
                    .iter()
                    .find(|asset| asset.id == clip.asset_id)
                    .ok_or(ProjectEditError::EditOutsideBounds)?;
                if asset.kind != AssetKind::Image {
                    if mode == SelectionTransform::TrimStart {
                        lower = lower.max(if clip.speed_milli == 1000 {
                            -i128::from(clip.source_start_ticks)
                        } else {
                            0
                        });
                    }
                    if mode == SelectionTransform::TrimEnd {
                        upper = upper.min(if clip.speed_milli == 1000 {
                            i128::from(asset.duration_ticks)
                                - i128::from(clip.source_start_ticks)
                                - i128::from(clip.source_duration_ticks())
                        } else {
                            0
                        });
                    }
                }
            }
            for other in items
                .iter()
                .filter(|other| other.lane == item.lane && other.id != item.id)
            {
                if mode==SelectionTransform::TrimEnd && ripple_ids.contains(&other.id) {continue;}
                if mode == SelectionTransform::Move && selected.contains(&other.id) {
                    continue;
                }
                if other.end <= item.start && mode != SelectionTransform::TrimEnd {
                    lower = lower.max(i128::from(other.end) - i128::from(item.start));
                }
                if other.start >= item.end && mode != SelectionTransform::TrimStart {
                    upper = upper.min(i128::from(other.start) - i128::from(item.end));
                }
                if other.start < item.end && item.start < other.end {
                    return Err(ProjectEditError::EditOutsideBounds);
                }
            }
        }
        if lower > upper {
            return Err(ProjectEditError::EditOutsideBounds);
        }
        Ok((
            lower.max(i128::from(i64::MIN)) as i64,
            upper.min(i128::from(i64::MAX)) as i64,
        ))
    }

    pub fn selection_timing_preview(
        &self,
        ids: &[String],
        mode: SelectionTransform,
        delta: i64,
    ) -> Vec<(String, u64, u64)> {
        let offset = |value: u64| (i128::from(value) + i128::from(delta)) as u64;
        self.selection_items()
            .into_iter()
            .filter(|item| ids.contains(&item.id))
            .map(|item| {
                let start = if mode != SelectionTransform::TrimEnd {
                    offset(item.start)
                } else {
                    item.start
                };
                let end = if mode != SelectionTransform::TrimStart {
                    offset(item.end)
                } else {
                    item.end
                };
                (item.id, start, end - start)
            })
            .collect()
    }

    pub fn selection_drag_preview(&self,ids:&[String],mode:SelectionTransform,delta:i64)->Vec<(String,u64,u64)> {
        let mut timings=self.selection_timing_preview(ids,mode,delta);
        if let Some(root)=self.selection_ripple_screen(ids,mode).and_then(|id|
            self.tracks.iter().flat_map(|track|&track.clips).find(|clip|clip.id==id)) {
            let end=root.timeline_start_ticks.saturating_add(root.duration_ticks);
            let later=self.tracks.iter().filter(|track|track.kind==TrackKind::Screen).flat_map(|track|&track.clips)
                .filter(|clip|clip.timeline_start_ticks>=end).map(|clip|clip.id.clone()).collect::<Vec<_>>();
            let later=self.expand_linked_ids(&later).into_iter().filter(|id|!ids.contains(id)).collect::<Vec<_>>();
            timings.extend(self.selection_timing_preview(&later,SelectionTransform::Move,delta));
        }
        timings
    }

    pub(super) fn transform_selection(
        &mut self,
        ids: &[String],
        mode: SelectionTransform,
        delta: i64,
    ) -> Result<(), ProjectEditError> {
        let (lower, upper) = self.selection_delta_bounds(ids, mode)?;
        if delta < lower || delta > upper {
            return Err(ProjectEditError::EditOutsideBounds);
        }
        if delta == 0 {
            return Ok(());
        }
        let timings = self.selection_timing_preview(ids, mode, delta);
        let ripple_screen=self.selection_ripple_screen(ids,mode);
        for (id, start, duration) in timings {
            if let Some(segment_id) = id.strip_prefix("caption-segment:") {
                let segment = self
                    .transcripts
                    .iter_mut()
                    .flat_map(|t| &mut t.segments)
                    .find(|s| s.id == segment_id)
                    .ok_or(ProjectEditError::TranscriptSegmentNotFound)?;
                let old_start = segment.start_ticks;
                let old_duration = segment.end_ticks - old_start;
                for word in &mut segment.words {
                    word.start_ticks = start
                        + ((u128::from(word.start_ticks - old_start) * u128::from(duration))
                            / u128::from(old_duration)) as u64;
                    word.end_ticks = start
                        + ((u128::from(word.end_ticks - old_start) * u128::from(duration))
                            / u128::from(old_duration)) as u64;
                    if word.start_ticks >= word.end_ticks {
                        return Err(ProjectEditError::InvalidTranscriptText);
                    }
                }
                segment.start_ticks = start;
                segment.end_ticks = start + duration;
                segment.linked_media = false;
            } else {
                match mode {
                    SelectionTransform::Move => {
                        self.tracks
                            .iter_mut()
                            .flat_map(|t| &mut t.clips)
                            .find(|c| c.id == id)
                            .unwrap()
                            .timeline_start_ticks = start;
                    }
                    SelectionTransform::TrimStart => {
                        self.apply_edit_unchecked(EditOperation::TrimStart {
                            clip_id: id.clone(),
                            delta_ticks: delta,
                        })?
                    }
                    SelectionTransform::TrimEnd => {
                        self.apply_clip_timing_edit_with_ripple(EditOperation::TrimEnd {
                            clip_id: id.clone(),
                            delta_ticks: delta
                                .checked_neg()
                                .ok_or(ProjectEditError::ArithmeticOverflow)?,
                        }, ripple_screen.as_ref()==Some(&id))?
                    }
                }
                let clip = self
                    .tracks
                    .iter_mut()
                    .flat_map(|t| &mut t.clips)
                    .find(|c| c.id == id)
                    .unwrap();
                let fades =
                    u128::from(clip.audio.fade_in_ticks) + u128::from(clip.audio.fade_out_ticks);
                if fades > u128::from(clip.duration_ticks) {
                    clip.audio.fade_in_ticks = (u128::from(clip.audio.fade_in_ticks)
                        * u128::from(clip.duration_ticks)
                        / fades) as u64;
                    clip.audio.fade_out_ticks = clip.duration_ticks - clip.audio.fade_in_ticks;
                }
            }
        }
        for track in &mut self.tracks {
            track.clips.sort_by_key(|clip| clip.timeline_start_ticks);
        }
        for track in &mut self.transcripts {
            track.segments.sort_by_key(|segment| segment.start_ticks);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> ProjectManifest {
        let mut project = ProjectManifest::new("selection", 10.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.add_recording_track(TrackKind::Microphone, "microphone.wav");
        project.add_recording_track(TrackKind::SystemAudio, "system-audio.wav");
        project.assets.push(ProjectAsset {
            id: "audio".into(),
            kind: AssetKind::Audio,
            is_element: false,
            generated: false,
            display_name: None,
            relative_path: "assets/audio.wav".into(),
            duration_ticks: 10_000_000,
            waveform: None,
        });
        project.assets.push(ProjectAsset {
            id: "shape".into(),
            kind: AssetKind::Image,
            is_element: true,
            generated: true,
            display_name: None,
            relative_path: "assets/shape.png".into(),
            duration_ticks: 1_000_000,
            waveform: None,
        });
        let clip = |id: &str, asset: &str, start: u64, length: u64| TimelineClip {
            id: id.into(),
            asset_id: asset.into(),
            timeline_start_ticks: start,
            duration_ticks: length,
            source_start_ticks: 1_000_000,
            source_duration_ticks: None,
            speed_milli: 1000,
            visual: Default::default(),
            audio: Default::default(),
            transition_out: None,
        };
        project.tracks.push(ProjectTrack {
            id: "audio-lane".into(),
            kind: TrackKind::Audio,
            name: "Audio".into(),
            muted: false,
            clips: vec![
                clip("a", "audio", 2_000_000, 1_000_000),
                clip("b", "audio", 4_000_000, 2_000_000),
            ],
        });
        project.tracks.push(ProjectTrack {
            id: "elements".into(),
            kind: TrackKind::Stickers,
            name: "Elements".into(),
            muted: false,
            clips: vec![clip("shape-clip", "shape", 2_000_000, 2_000_000)],
        });
        project
            .apply_edit(EditOperation::AddCaption {
                start_ticks: 2_000_000,
                end_ticks: 3_000_000,
                text: "Hello world".into(),
            })
            .unwrap();
        project.validate().unwrap();
        project
    }
    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).into()).collect()
    }
    fn apply(
        project: &mut ProjectManifest,
        names: &[&str],
        mode: SelectionTransform,
        delta: i64,
    ) -> Result<(), ProjectEditError> {
        project.apply_edit(EditOperation::TransformSelection {
            ids: ids(names),
            mode,
            delta_ticks: delta,
        })
    }
    fn clip<'a>(project: &'a ProjectManifest, id: &str) -> &'a TimelineClip {
        project
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .find(|c| c.id == id)
            .unwrap()
    }

    #[test]
    fn mixed_selection_moves_by_one_offset_and_preserves_recorded_stems() {
        let mut project = fixture();
        let original = project.clone();
        let caption = format!("caption-segment:{}", project.transcripts[0].segments[0].id);
        apply(
            &mut project,
            &["a", "b", "shape-clip", &caption],
            SelectionTransform::Move,
            1_000_000,
        )
        .unwrap();
        assert_eq!(clip(&project, "a").timeline_start_ticks, 3_000_000);
        assert_eq!(clip(&project, "b").timeline_start_ticks, 5_000_000);
        assert_eq!(clip(&project, "shape-clip").timeline_start_ticks, 3_000_000);
        assert_eq!(project.transcripts[0].segments[0].start_ticks, 3_000_000);
        assert_eq!(
            project.transcripts[0].segments[0].words[0].start_ticks,
            original.transcripts[0].segments[0].words[0].start_ticks + 1_000_000
        );
        for id in ["clip-screen", "clip-microphone", "clip-system_audio"] {
            assert_eq!(clip(&project, id), clip(&original, id));
        }
    }
    #[test]
    fn selected_adjacent_clips_move_atomically_without_intermediate_collisions() {
        let mut project = fixture();
        project
            .tracks
            .iter_mut()
            .find(|t| t.id == "audio-lane")
            .unwrap()
            .clips[1]
            .timeline_start_ticks = 3_000_000;
        apply(
            &mut project,
            &["a", "b"],
            SelectionTransform::Move,
            1_000_000,
        )
        .unwrap();
        assert_eq!(
            clip(&project, "a").timeline_start_ticks + clip(&project, "a").duration_ticks,
            clip(&project, "b").timeline_start_ticks
        );
    }
    #[test]
    fn common_edge_delta_preserves_different_lengths_and_source_offsets() {
        let mut project = fixture();
        apply(
            &mut project,
            &["a", "b"],
            SelectionTransform::TrimStart,
            500_000,
        )
        .unwrap();
        assert_eq!(clip(&project, "a").duration_ticks, 500_000);
        assert_eq!(clip(&project, "b").duration_ticks, 1_500_000);
        assert_eq!(clip(&project, "a").source_start_ticks, 1_500_000);
        apply(
            &mut project,
            &["a", "b"],
            SelectionTransform::TrimEnd,
            500_000,
        )
        .unwrap();
        assert_eq!(clip(&project, "a").duration_ticks, 1_000_000);
        assert_eq!(clip(&project, "b").duration_ticks, 2_000_000);
    }
    #[test]
    fn collisions_zero_and_source_limits_reject_the_whole_edit() {
        let mut project = fixture();
        let original = project.clone();
        for (names, mode, delta) in [
            (ids(&["a"]), SelectionTransform::Move, 2_000_000),
            (ids(&["a", "b"]), SelectionTransform::Move, -3_000_000),
            (ids(&["a", "b"]), SelectionTransform::TrimStart, -1_000_001),
            (ids(&["a", "b"]), SelectionTransform::TrimEnd, 1_000_001),
            (ids(&["a", "b"]), SelectionTransform::TrimStart, 1_000_000),
        ] {
            assert!(
                project
                    .apply_edit(EditOperation::TransformSelection {
                        ids: names,
                        mode,
                        delta_ticks: delta
                    })
                    .is_err()
            );
            assert_eq!(project, original);
        }
        assert_eq!(
            project
                .selection_delta_bounds(&ids(&["a", "b"]), SelectionTransform::TrimEnd)
                .unwrap()
                .1,
            1_000_000
        );
    }
    #[test]
    fn captions_resize_with_elements_without_changing_words() {
        let mut project = fixture();
        let caption = format!("caption-segment:{}", project.transcripts[0].segments[0].id);
        let text = project.transcripts[0].segments[0].text();
        apply(
            &mut project,
            &["shape-clip", &caption],
            SelectionTransform::TrimEnd,
            1_000_000,
        )
        .unwrap();
        assert_eq!(clip(&project, "shape-clip").duration_ticks, 3_000_000);
        assert_eq!(project.transcripts[0].segments[0].end_ticks, 4_000_000);
        assert_eq!(project.transcripts[0].segments[0].text(), text);
        project.validate().unwrap();
    }
    #[test]
    fn default_capture_tracks_and_invalid_selection_are_not_editable_as_groups() {
        let mut project = fixture();
        let original = project.clone();
        for selected in [
            ids(&["a", "clip-microphone"]),
            ids(&["clip-system_audio"]),
            ids(&["a", "a"]),
            Vec::new(),
            vec!["a".into(); 513],
        ] {
            assert!(
                project
                    .apply_edit(EditOperation::TransformSelection {
                        ids: selected,
                        mode: SelectionTransform::Move,
                        delta_ticks: 1
                    })
                    .is_err()
            );
            assert_eq!(project, original);
        }
    }
    #[test]
    fn extending_touching_selected_clips_stops_and_fades_stay_valid() {
        let mut project = fixture();
        let track = project
            .tracks
            .iter_mut()
            .find(|t| t.id == "audio-lane")
            .unwrap();
        track.clips[1].timeline_start_ticks = 3_000_000;
        track.clips[0].audio.fade_in_ticks = 500_000;
        track.clips[0].audio.fade_out_ticks = 500_000;
        assert_eq!(
            project
                .selection_delta_bounds(&ids(&["a", "b"]), SelectionTransform::TrimEnd)
                .unwrap()
                .1,
            0
        );
        apply(
            &mut project,
            &["a", "b"],
            SelectionTransform::TrimEnd,
            -500_000,
        )
        .unwrap();
        assert_eq!(
            clip(&project, "a").audio.fade_in_ticks + clip(&project, "a").audio.fade_out_ticks,
            500_000
        );
    }
    #[test]
    fn group_edit_roundtrips_and_zero_delta_is_a_no_op() {
        let mut project = fixture();
        let original = project.clone();
        // Captions deliberately become unlinked only when actually retimed.
        apply(&mut project, &["a", "b"], SelectionTransform::Move, 0).unwrap();
        assert_eq!(project, original);
        let operation = EditOperation::TransformSelection {
            ids: ids(&["a", "b"]),
            mode: SelectionTransform::Move,
            delta_ticks: 1_000_000,
        };
        assert_eq!(
            serde_json::from_str::<EditOperation>(&serde_json::to_string(&operation).unwrap())
                .unwrap(),
            operation
        );
    }
}
