use super::*;

impl EditOperation {
    pub fn is_video_transition_edit(&self) -> bool {
        matches!(self, Self::SetTransition { .. } | Self::SetTransitions { .. })
    }
    pub fn changes_timeline_extent(&self) -> bool {
        matches!(
            self,
            Self::TrimStart { .. }
                | Self::FitMediaToCaptions { .. }
                | Self::SetTransition { .. }
                | Self::SetTransitions { .. }
                | Self::TransformSelection { .. }
                | Self::DeleteSelection { .. }
                | Self::TrimEnd { .. }
                | Self::TrimAudioToVideoEnd { .. }
                | Self::DeleteClip { .. }
                | Self::DuplicateVideo { .. }
                | Self::Move { .. }
                | Self::MoveElementToTrack { .. }
                | Self::MoveAudioToTrack { .. }
                | Self::SetClipSpeed { .. }
                | Self::SetTrackSpeed { .. }
                | Self::StitchTrack { .. }
                | Self::DeleteRange { .. }
                | Self::RemoveCaption { .. }
                | Self::SetCaptionTiming { .. }
                | Self::UpdateCaption { .. }
                | Self::DeleteTranscriptWords { .. }
        )
    }
}

impl ProjectManifest {
    /// Editing never deletes source assets. Keep using the original visual
    /// reference for canvas geometry, even when its last timeline clip is gone.
    pub fn canvas_reference_asset(&self) -> Option<&ProjectAsset> {
        self.recording_source_asset_id.as_ref()
            .and_then(|id|self.assets.iter().find(|asset| &asset.id==id
                && matches!(asset.kind,AssetKind::Video|AssetKind::Image)))
            .or_else(||self.assets.iter().find(|asset|matches!(asset.kind,AssetKind::Video|AssetKind::Image) && !asset.is_element))
    }

    pub fn has_timeline_content(&self) -> bool {
        self.tracks.iter().any(|track|track.clips.iter().any(|clip|clip.duration_ticks>0))
            || self.transcripts.iter().any(|track|!track.segments.is_empty())
    }

    /// Assets retain original source lengths; placed clips and caption cues own
    /// the edited end. Internal gaps and independently positioned media count.
    pub fn timeline_content_end_ticks(&self) -> Option<u64> {
        let media_end=self.tracks
            .iter()
            .flat_map(|track| &track.clips)
            .try_fold(0, |end, clip| {
                Some(end.max(clip.timeline_start_ticks.checked_add(clip.duration_ticks)?))
            })?;
        Some(self.transcripts.iter().flat_map(|track|&track.segments)
            .fold(media_end,|end,segment|end.max(segment.end_ticks)))
    }

    pub(super) fn refresh_edited_duration(&mut self) -> Result<(), ProjectEditError> {
        self.duration_ticks = self
            .timeline_content_end_ticks()
            .ok_or(ProjectEditError::ArithmeticOverflow)?
            .max(self.timeline_pauses.iter().map(|pause|pause.at_ticks).max().unwrap_or(0));
        Ok(())
    }

    // Repair only the known pre-17 recorder bug: the unedited source duration
    // was retained after a packed source-owned screen track was shortened.
    // Arbitrary timelines, imported media, independent tails and internal
    // screen gaps are deliberately left alone. Decoding never writes a file.
    pub(super) fn repair_legacy_recording_duration(&mut self) {
        let Some(timestamp) = self.project_id.strip_prefix("kelios-") else { return; };
        if !(13..=20).contains(&timestamp.len()) || !timestamp.bytes().all(|byte| byte.is_ascii_digit()) { return; }
        let Some(owner) = self.recording_source_asset_id.as_ref() else {
            return;
        };
        let Some(asset) = self.assets.iter().find(|asset| &asset.id == owner) else {
            return;
        };
        if asset.kind != AssetKind::Video
            || asset.display_name.is_some()
            || asset.generated
            || self.duration_ticks != asset.duration_ticks
        {
            return;
        }
        if self.tracks.iter().any(|track| {
            !track.clips.is_empty()
                && !matches!(
                    track.kind,
                    TrackKind::Screen
                        | TrackKind::Camera
                        | TrackKind::Microphone
                        | TrackKind::SystemAudio
                        | TrackKind::Annotations
                )
        }) {
            return;
        }
        let Some(screen) = self
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Screen)
        else {
            return;
        };
        if screen.clips.is_empty() || screen.clips.iter().any(|clip| &clip.asset_id != owner) {
            return;
        }
        let mut clips: Vec<_> = screen.clips.iter().collect();
        clips.sort_by_key(|clip| clip.timeline_start_ticks);
        let mut end = 0;
        let mut shortened_source = false;
        for clip in clips {
            if clip.timeline_start_ticks != end {
                return;
            }
            let Some(next) = end.checked_add(clip.duration_ticks) else {
                return;
            };
            end = next;
            shortened_source |=
                clip.source_start_ticks > 0 || clip.source_duration_ticks() < asset.duration_ticks;
        }
        if shortened_source
            && end < self.duration_ticks
            && self.timeline_content_end_ticks() == Some(end)
        {
            self.duration_ticks = end;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn recording() -> ProjectManifest {
        let mut project = ProjectManifest::new("kelios-1700000000000", 3920.106667, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.add_recording_track(TrackKind::SystemAudio, "system-audio.wav");
        project
    }
    #[test]
    fn keeping_middle_segment_shrinks_timeline_and_preserves_sources_and_linked_audio() {
        let mut project = recording();
        let assets = project.assets.clone();
        project
            .apply_edit(EditOperation::Split {
                clip_id: "clip-screen".into(),
                timeline_ticks: 1_574_053_333,
            })
            .unwrap();
        let middle = project.tracks[0].clips[1].id.clone();
        project
            .apply_edit(EditOperation::Split {
                clip_id: middle.clone(),
                timeline_ticks: 1_637_986_666,
            })
            .unwrap();
        let last = project.tracks[0].clips[2].id.clone();
        project
            .apply_edit(EditOperation::DeleteClip { clip_id: last })
            .unwrap();
        project
            .apply_edit(EditOperation::DeleteClip {
                clip_id: "clip-screen".into(),
            })
            .unwrap();
        assert_eq!(project.duration_ticks, 63_933_333);
        assert_eq!(project.assets, assets);
        for track in &project.tracks {
            assert_eq!(track.clips.len(), 1);
            let clip = &track.clips[0];
            assert_eq!(clip.timeline_start_ticks, 0);
            assert_eq!(clip.source_start_ticks, 1_574_053_333);
            assert_eq!(clip.duration_ticks, project.duration_ticks);
        }
        assert_eq!(
            decode_manifest(&encode_manifest(&project).unwrap(), "long").unwrap(),
            project
        );
        project
            .apply_edit(EditOperation::SetTrackSpeed {
                track_id: "track-screen".into(),
                speed_milli: 2000,
            })
            .unwrap();
        assert_eq!(project.duration_ticks, 31_966_667);
    }
    #[test]
    fn independent_audio_end_is_preserved_after_screen_trim() {
        let mut project = recording();
        let original_end = project.duration_ticks;
        project.add_recording_track(TrackKind::Audio, "music.wav");
        // An independently placed lane must not be mistaken for a linked sidecar.
        project.tracks[2].clips[0].id = "independent-music".into();
        project.tracks[2].clips[0].source_start_ticks = 1;
        project.tracks[2].clips[0].duration_ticks = original_end - 1;
        project.tracks[2].clips[0].timeline_start_ticks = 1;
        project.tracks[2].clips[0].source_duration_ticks = Some(original_end - 1);
        project.tracks[2].clips[0].asset_id = "asset-independent".into();
        let mut asset = project.assets[2].clone();
        asset.id = "asset-independent".into();
        asset.display_name = Some("music".into());
        project.assets.push(asset);
        project
            .apply_edit(EditOperation::TrimEnd {
                clip_id: "clip-screen".into(),
                delta_ticks: 100_000_000,
            })
            .unwrap();
        assert_eq!(project.duration_ticks, original_end);
    }
    #[test]
    fn legacy_repair_is_in_memory_and_does_not_shrink_arbitrary_empty_tails() {
        let mut project = recording();
        for track in &mut project.tracks {
            track.clips[0].source_start_ticks = 1_574_053_333;
            track.clips[0].source_duration_ticks = Some(63_933_333);
            track.clips[0].duration_ticks = 63_933_333;
        }
        let mut value = serde_json::to_value(&project).unwrap();
        value["schema_version"] = serde_json::json!(16);
        let bytes = serde_json::to_vec(&value).unwrap();
        assert_eq!(
            decode_manifest(&bytes, "long").unwrap().duration_ticks,
            63_933_333
        );
        // A non-original duration is ambiguous: preserve it, rather than guess.
        value["duration_ticks"] = serde_json::json!(3_000_000_000u64);
        assert_eq!(
            decode_manifest(&serde_json::to_vec(&value).unwrap(), "long")
                .unwrap()
                .duration_ticks,
            3_000_000_000
        );
        value["duration_ticks"] = serde_json::json!(project.duration_ticks);
        value["project_id"] = serde_json::json!("intentional-custom-timeline");
        assert_eq!(decode_manifest(&serde_json::to_vec(&value).unwrap(), "custom").unwrap().duration_ticks, project.duration_ticks);
    }

    #[test]
    fn zero_content_and_internal_gaps_have_correct_extents() {
        let mut project = recording();
        project
            .apply_edit(EditOperation::DeleteClip {
                clip_id: "clip-screen".into(),
            })
            .unwrap();
        assert_eq!(project.duration_ticks, 0);
        project.validate().unwrap();
        let mut project = recording();
        project.tracks[0].clips[0].duration_ticks = 1_000_000;
        project.tracks[0].clips[0].source_duration_ticks = Some(1_000_000);
        project.tracks[0].clips[0].timeline_start_ticks = 5_000_000;
        project.tracks[1].clips.clear();
        project.refresh_edited_duration().unwrap();
        assert_eq!(project.duration_ticks, 6_000_000);
        assert_eq!(project.tracks[0].clips[0].timeline_start_ticks, 5_000_000);
    }
    #[test]
    fn deleting_last_main_video_preserves_independent_content_and_source_geometry() {
        let mut project=ProjectManifest::new("background-timeline",3.0,30);
        for (kind,path) in [(TrackKind::Screen,"screen.mp4"),(TrackKind::Microphone,"mic.wav"),(TrackKind::SystemAudio,"system.wav"),(TrackKind::Camera,"camera.mp4"),(TrackKind::Annotations,"drawings.json")] {
            project.add_recording_track(kind,path);
        }
        for (id,kind,duration,is_element) in [("music",AssetKind::Audio,2_000_000,false),("element",AssetKind::Image,1_000_000,true)] {
            project.assets.push(ProjectAsset {id:id.into(),kind,display_name:Some(id.into()),is_element,generated:false,relative_path:format!("{id}.bin"),duration_ticks:duration,waveform:None});
            project.apply_edit(EditOperation::AddAssetToTimeline {asset_id:id.into(),timeline_start_ticks:500_000,as_element:is_element}).unwrap();
        }
        project.apply_edit(EditOperation::AddCaption {start_ticks:500_000,end_ticks:1_750_000,text:"Still here".into()}).unwrap();
        let before=project.clone();
        let independent=project.tracks.iter().filter(|track|matches!(track.kind,TrackKind::Audio|TrackKind::Stickers|TrackKind::Captions)).cloned().collect::<Vec<_>>();
        project.apply_edit(EditOperation::DeleteClip {clip_id:"clip-screen".into()}).unwrap();
        assert_eq!(project.duration_ticks,2_500_000);
        assert!(project.has_timeline_content());
        assert!(project.tracks.iter().filter(|track|matches!(track.kind,TrackKind::Screen|TrackKind::Microphone|TrackKind::SystemAudio|TrackKind::Camera|TrackKind::Annotations)).all(|track|track.clips.is_empty()));
        assert_eq!(project.tracks.iter().filter(|track|matches!(track.kind,TrackKind::Audio|TrackKind::Stickers|TrackKind::Captions)).cloned().collect::<Vec<_>>(),independent);
        assert_eq!(project.transcripts,before.transcripts);
        assert_eq!(project.assets,before.assets);
        assert_eq!(project.frame_rate,before.frame_rate);
        assert_eq!(project.output_canvas,before.output_canvas);
        assert_eq!(project.canvas_reference_asset(),before.canvas_reference_asset());
        let reopened=decode_manifest(&encode_manifest(&project).unwrap(),"background-timeline").unwrap();
        assert_eq!(reopened,project);
    }
    #[test]
    fn empty_timeline_keeps_reference_and_can_accept_media_again() {
        let mut project=recording();
        let reference=project.canvas_reference_asset().unwrap().id.clone();
        project.apply_edit(EditOperation::DeleteClip {clip_id:"clip-screen".into()}).unwrap();
        assert!(!project.has_timeline_content());
        assert_eq!(project.canvas_reference_asset().unwrap().id,reference);
        project.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:reference}).unwrap();
        assert!(project.has_timeline_content());
        project.validate().unwrap();
    }
    #[test]
    fn captions_alone_own_duration_until_the_last_caption_is_removed() {
        let mut project=ProjectManifest::new("captions-only",4.0,24);
        project.add_recording_track(TrackKind::Screen,"screen.mp4");
        project.apply_edit(EditOperation::AddCaption {start_ticks:1_000_000,end_ticks:3_000_000,text:"Still visible".into()}).unwrap();
        project.apply_edit(EditOperation::DeleteClip {clip_id:"clip-screen".into()}).unwrap();
        assert!(project.has_timeline_content());
        assert_eq!(project.duration_ticks,3_000_000);
        let id=project.transcripts[0].segments[0].id.clone();
        project.apply_edit(EditOperation::SetCaptionTiming {segment_id:id.clone(),start_ticks:500_000,end_ticks:2_000_000}).unwrap();
        assert_eq!(project.duration_ticks,2_000_000);
        project.apply_edit(EditOperation::RemoveCaption {segment_id:id}).unwrap();
        assert_eq!(project.duration_ticks,0);
        assert!(!project.has_timeline_content());
        project.validate().unwrap();
    }
}
