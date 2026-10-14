use super::*;

impl EditOperation {
    pub fn changes_timeline_extent(&self) -> bool {
        matches!(
            self,
            Self::TrimStart { .. }
                | Self::TransformSelection { .. }
                | Self::TrimEnd { .. }
                | Self::TrimAudioToVideoEnd { .. }
                | Self::DeleteClip { .. }
                | Self::Move { .. }
                | Self::MoveElementToTrack { .. }
                | Self::MoveAudioToTrack { .. }
                | Self::SetClipSpeed { .. }
                | Self::SetTrackSpeed { .. }
                | Self::StitchTrack { .. }
                | Self::DeleteRange { .. }
        )
    }
}

impl ProjectManifest {
    /// Assets retain original source lengths; only placed timeline clips own
    /// the edited end. Internal gaps and independently positioned media count.
    pub fn timeline_content_end_ticks(&self) -> Option<u64> {
        self.tracks
            .iter()
            .flat_map(|track| &track.clips)
            .try_fold(0, |end, clip| {
                Some(end.max(clip.timeline_start_ticks.checked_add(clip.duration_ticks)?))
            })
    }

    pub(super) fn refresh_edited_duration(&mut self) -> Result<(), ProjectEditError> {
        self.duration_ticks = self
            .timeline_content_end_ticks()
            .ok_or(ProjectEditError::ArithmeticOverflow)?;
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
}
