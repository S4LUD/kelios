use super::*;

/// Explicit ownership, not a list of clips to copy settings onto. Track-owned
/// filters must also affect clips subsequently placed on that track.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "snake_case", deny_unknown_fields)]
pub enum VideoFilterScope {
    Clip { track_id: String, clip_id: String },
    Track { track_id: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_transition_round_trips_and_legacy_ids_remain_compatible() {
        assert_eq!(TransitionKind::ALL.len(),16);
        assert_eq!(serde_json::from_str::<TransitionKind>("\"gauss\"").unwrap(),TransitionKind::Blur);
        assert!(TransitionKind::ALL.iter().all(|kind|kind.key()!="gauss"));
        let mut keys=std::collections::HashSet::new();
        let mut labels=std::collections::HashSet::new();
        for kind in TransitionKind::ALL {
            assert!(keys.insert(kind.key()));assert!(labels.insert(kind.label()));
            assert_eq!(serde_json::from_str::<TransitionKind>(&format!("\"{}\"",kind.key())).unwrap(),kind);
            let mut project=fixture();
            let before=project.clone();
            project.apply_edit(EditOperation::SetTransitions {scope:all(),transition:Some(ClipTransition { speed_base_duration_ticks: None, inserted: false,kind,duration_ticks:400_000})}).unwrap();
            assert_eq!(project.duration_ticks,before.duration_ticks);assert_eq!(project.assets,before.assets);
            assert_eq!(decode_manifest(&encode_manifest(&project).unwrap(),"effects").unwrap(),project);
        }
        assert_eq!(TransitionKind::Fade.label(),"Overlap");
        assert_eq!(TransitionKind::DipToBlack.label(),"Black Flash");
        assert_eq!(TransitionKind::SlideLeft.label(),"Move Left");
        assert!(serde_json::from_str::<TransitionKind>("\"unknown\"").is_err());
    }

    #[test]
    fn preset_replacement_is_atomic_and_preserves_other_scope() {
        let mut project=fixture();
        let clip=VideoFilterScope::Clip {track_id:"track-screen".into(),clip_id:"clip-screen".into()};
        let track=VideoFilterScope::Track {track_id:"track-screen".into()};
        let settings=VideoAdjustments {warmth:28,vibrance:10,..Default::default()};
        let operation=EditOperation::SetScopedVideoAdjustments {scope:clip.clone(),settings};
        let serialized=serde_json::to_string(&operation).unwrap();
        project.apply_edit(serde_json::from_str(&serialized).unwrap()).unwrap();
        project.apply_edit(EditOperation::SetScopedVideoAdjustments {scope:track,settings:VideoAdjustments {contrast:12,..Default::default()}}).unwrap();
        assert_eq!(project.scoped_video_adjustments(&clip).unwrap(),settings);
        let before=project.clone();
        assert!(project.apply_edit(EditOperation::SetScopedVideoAdjustments {scope:clip.clone(),settings:VideoAdjustments {warmth:101,..settings}}).is_err());
        assert_eq!(project,before);
        project.apply_edit(EditOperation::SetScopedVideoAdjustments {scope:clip,settings:Default::default()}).unwrap();
        assert!(project.clip_video_adjustments.is_empty());
        assert_eq!(project.video_adjustments.contrast,12);
        assert_eq!(project.duration_ticks,before.duration_ticks);
        assert_eq!(project.assets,before.assets);
    }

    #[test]
    fn clip_adjustments_are_independent_persist_and_follow_splits_copies_and_range_cuts() {
        let mut project=ProjectManifest::new("scoped-filters",6.0,30);
        project.add_recording_track(TrackKind::Screen,"screen.mp4");
        let clip=VideoFilterScope::Clip {track_id:"track-screen".into(),clip_id:"clip-screen".into()};
        let track=VideoFilterScope::Track {track_id:"track-screen".into()};
        project.apply_edit(EditOperation::SetScopedVideoAdjustment {scope:clip.clone(),property:VideoAdjustmentProperty::Warmth,value:40}).unwrap();
        project.apply_edit(EditOperation::SetScopedVideoAdjustment {scope:track.clone(),property:VideoAdjustmentProperty::Contrast,value:20}).unwrap();
        let assets=project.assets.clone();
        assert_eq!(project.scoped_video_adjustments(&clip).unwrap().warmth,40);
        assert_eq!(project.scoped_video_adjustments(&track).unwrap().contrast,20);
        project.apply_edit(EditOperation::DeleteRange {start_ticks:2_000_000,end_ticks:3_000_000}).unwrap();
        assert_eq!(project.clip_video_adjustments.len(),2);
        let other=project.tracks[0].clips[1].id.clone();
        project.apply_edit(EditOperation::Split {clip_id:other.clone(),timeline_ticks:3_000_000}).unwrap();
        assert_eq!(project.clip_video_adjustments.len(),3);
        project.apply_edit(EditOperation::DuplicateVideo {clip_id:other.clone()}).unwrap();
        assert_eq!(project.clip_video_adjustments.len(),4);
        assert!(project.clip_video_adjustments.values().all(|settings|settings.warmth==40));
        project.apply_edit(EditOperation::ResetScopedVideoAdjustments {scope:clip.clone()}).unwrap();
        assert!(project.scoped_video_adjustments(&clip).unwrap().neutral());
        assert_eq!(project.video_adjustments.contrast,20);
        project.apply_edit(EditOperation::ResetScopedVideoAdjustments {scope:track}).unwrap();
        assert!(project.video_adjustments.neutral());
        assert_eq!(project.clip_video_adjustments.len(),3);
        project.apply_edit(EditOperation::DeleteClip {clip_id:other}).unwrap();
        assert_eq!(project.clip_video_adjustments.len(),2);
        assert_eq!(project.assets,assets);
        assert_eq!(decode_manifest(&encode_manifest(&project).unwrap(),"scoped-filters").unwrap(),project);
    }

    #[test]
    fn scoped_adjustments_reject_invalid_values_and_old_manifests_migrate_neutrally() {
        let mut project=fixture();
        let before=project.clone();
        assert!(project.apply_edit(EditOperation::SetScopedVideoAdjustment {scope:VideoFilterScope::Clip {track_id:"track-screen".into(),clip_id:"clip-screen".into()},property:VideoAdjustmentProperty::Contrast,value:101}).is_err());
        assert_eq!(project,before);
        let mut legacy=serde_json::to_value(&project).unwrap();legacy["schema_version"]=19.into();
        legacy.as_object_mut().unwrap().remove("clip_video_adjustments");
        let loaded=decode_manifest(&serde_json::to_vec(&legacy).unwrap(),"effects").unwrap();
        assert_eq!(loaded.schema_version,CURRENT_SCHEMA_VERSION);
        assert!(loaded.clip_video_adjustments.is_empty());
        assert_eq!(loaded.video_adjustments,project.video_adjustments);
    }

    fn fixture() -> ProjectManifest {
        let mut project = ProjectManifest::new("effects", 6.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        for timeline_ticks in [4_000_000, 2_000_000] {
            project
                .apply_edit(EditOperation::Split {
                    clip_id: "clip-screen".into(),
                    timeline_ticks,
                })
                .unwrap();
        }
        project
    }
    fn all() -> TransitionEditScope {
        TransitionEditScope::AllCuts {
            track_id: "track-screen".into(),
        }
    }
    fn fade(duration_ticks: u64) -> Option<ClipTransition> {
        Some(ClipTransition { speed_base_duration_ticks: None, inserted: false,
            kind: TransitionKind::Fade,
            duration_ticks,
        })
    }
    fn cut_scope(cut: &VideoCut) -> TransitionEditScope {
        TransitionEditScope::Cut {
            track_id: cut.track_id.clone(),
            from_clip_id: cut.from_clip_id.clone(),
            to_clip_id: cut.to_clip_id.clone(),
        }
    }

    #[test]
    fn filter_ownership_and_clip_before_track_order_are_explicit() {
        let mut project = fixture();
        let scope = VideoFilterScope::Track {
            track_id: "track-screen".into(),
        };
        let resolved = project.resolve_video_filter_scope(&scope).unwrap();
        assert_eq!(resolved.owner, scope);
        assert_eq!(resolved.clip_ids.len(), 3);
        let passes = project
            .video_filter_passes("track-screen", "clip-screen")
            .unwrap();
        assert_eq!(
            passes,
            [
                VideoFilterScope::Clip {
                    track_id: "track-screen".into(),
                    clip_id: "clip-screen".into()
                },
                scope.clone()
            ]
        );
        project
            .apply_edit(EditOperation::DuplicateVideo {
                clip_id: "clip-screen".into(),
            })
            .unwrap();
        let later = project.resolve_video_filter_scope(&scope).unwrap();
        assert_eq!(
            later.owner, scope,
            "Track ownership must survive subsequent clip additions"
        );
        assert_eq!(later.clip_ids.len(), 4);
        assert_eq!(
            project
                .resolve_video_filter_scope(&passes[0])
                .unwrap()
                .clip_ids,
            vec!["clip-screen"]
        );
    }

    #[test]
    fn filters_reject_wrong_owners_non_video_and_missing_targets() {
        let mut project = fixture();
        project.add_recording_track(TrackKind::Microphone, "mic.wav");
        assert!(
            project
                .resolve_video_filter_scope(&VideoFilterScope::Track {
                    track_id: "track-microphone".into()
                })
                .is_err()
        );
        assert!(
            project
                .resolve_video_filter_scope(&VideoFilterScope::Clip {
                    track_id: "track-microphone".into(),
                    clip_id: "clip-screen".into()
                })
                .is_err()
        );
        assert!(
            project
                .resolve_video_filter_scope(&VideoFilterScope::Clip {
                    track_id: "track-screen".into(),
                    clip_id: "deleted".into()
                })
                .is_err()
        );
        assert!(
            project
                .resolve_video_filter_scope(&VideoFilterScope::Track {
                    track_id: "deleted".into()
                })
                .is_err()
        );
        project.assets[0].kind = AssetKind::Image;
        project.assets[0].is_element = true;
        assert!(
            project
                .resolve_video_filter_scope(&VideoFilterScope::Track {
                    track_id: "track-screen".into()
                })
                .is_err()
        );
        assert!(
            project
                .video_filter_passes("track-screen", "clip-screen")
                .is_err()
        );
    }

    #[test]
    fn stale_cut_cannot_retarget_new_neighbors_and_failed_edit_is_atomic() {
        let mut project = fixture();
        let scope = cut_scope(&project.video_transition_cuts("track-screen").unwrap()[0]);
        project
            .apply_edit(EditOperation::Split {
                clip_id: "clip-screen".into(),
                timeline_ticks: 1_000_000,
            })
            .unwrap();
        let before = project.clone();
        assert!(
            project
                .apply_edit(EditOperation::SetTransitions {
                    scope,
                    transition: fade(300_000)
                })
                .is_err()
        );
        assert_eq!(project, before);
    }

    #[test]
    fn all_cuts_apply_atomically_persist_and_preserve_timing_audio_and_sources() {
        let mut project = fixture();
        project.add_recording_track(TrackKind::SystemAudio, "system.wav");
        let before = project.clone();
        let operation = EditOperation::SetTransitions {
            scope: all(),
            transition: fade(8_000_000),
        };
        assert!(operation.changes_timeline_extent());
        assert!(operation.is_video_transition_edit());
        let plan = project
            .plan_transition_edit(&all(), fade(8_000_000))
            .unwrap();
        assert_eq!(plan.len(), 2);
        assert_eq!(project, before, "Planning must be read-only");
        project.apply_edit(operation).unwrap();
        assert_eq!(project.duration_ticks, before.duration_ticks);
        assert_eq!(project.assets, before.assets);
        assert_eq!(project.tracks[1], before.tracks[1]);
        for (actual, original) in project.tracks[0].clips.iter().zip(&before.tracks[0].clips) {
            assert_eq!(
                (
                    actual.timeline_start_ticks,
                    actual.duration_ticks,
                    actual.source_start_ticks
                ),
                (
                    original.timeline_start_ticks,
                    original.duration_ticks,
                    original.source_start_ticks
                )
            );
        }
        assert!(
            project.tracks[0].clips[..2].iter().all(|clip| clip
                .transition_out
                .unwrap()
                .duration_ticks
                == 1_000_000)
        );
        assert!(
            project.tracks[0]
                .clips
                .last()
                .unwrap()
                .transition_out
                .is_none()
        );
        let bytes = encode_manifest(&project).unwrap();
        assert_eq!(decode_manifest(&bytes, "effects").unwrap(), project);
        let after = project.clone();
        project
            .apply_edit(EditOperation::SetTransitions {
                scope: all(),
                transition: None,
            })
            .unwrap();
        assert_eq!(
            project, before,
            "Scope reset must not disturb other project data"
        );
        project
            .apply_edit(EditOperation::SetTransitions {
                scope: all(),
                transition: fade(8_000_000),
            })
            .unwrap();
        assert_eq!(
            project, after,
            "Reapplying the same transaction is deterministic"
        );
    }

    #[test]
    fn explicit_cut_does_not_touch_other_cuts_and_zero_duration_fails() {
        let mut project = fixture();
        let scope = cut_scope(&project.video_transition_cuts("track-screen").unwrap()[0]);
        let before = project.clone();
        assert!(
            project
                .apply_edit(EditOperation::SetTransitions {
                    scope: all(),
                    transition: fade(0)
                })
                .is_err()
        );
        assert_eq!(project, before);
        project
            .apply_edit(EditOperation::SetTransitions {
                scope,
                transition: fade(450_000),
            })
            .unwrap();
        assert!(project.tracks[0].clips[0].transition_out.is_some());
        assert!(project.tracks[0].clips[1].transition_out.is_none());
    }

    #[test]
    fn scopes_do_not_match_gaps_audio_or_single_clip_tracks() {
        let mut project = fixture();
        project.tracks[0].clips[1].timeline_start_ticks += 100_000;
        project.tracks[0].clips[1].duration_ticks -= 100_000;
        assert_eq!(
            project.video_transition_cuts("track-screen").unwrap().len(),
            1
        );
        project.add_recording_track(TrackKind::Camera, "camera.mp4");
        assert!(project.video_transition_cuts("track-camera").is_err());
        project.tracks[0].clips.truncate(1);
        assert!(project.plan_transition_edit(&all(), fade(300_000)).is_err());
    }

    #[test]
    fn duration_bounds_follow_timebase_and_fractional_frame_rate() {
        let mut project = fixture();
        project.timebase.ticks_per_second = 90_000;
        project.frame_rate = FrameRate {
            numerator: 30_000,
            denominator: 1001,
        };
        project.duration_ticks = 540_000;
        for asset in &mut project.assets {
            asset.duration_ticks = 540_000;
        }
        for clip in &mut project.tracks[0].clips {
            clip.timeline_start_ticks = clip.timeline_start_ticks / 1000 * 90;
            clip.source_start_ticks = clip.source_start_ticks / 1000 * 90;
            clip.duration_ticks = clip.duration_ticks / 1000 * 90;
            clip.source_duration_ticks = clip.source_duration_ticks.map(|ticks| ticks / 1000 * 90);
        }
        project.validate().unwrap();
        project
            .apply_edit(EditOperation::SetTransitions {
                scope: all(),
                transition: fade(u64::MAX),
            })
            .unwrap();
        for clip in &project.tracks[0].clips[..2] {
            let duration = clip.transition_out.unwrap().duration_ticks;
            assert_eq!(duration % 3003, 0);
            assert!(duration <= 90_000 && duration >= 4500);
        }
        assert_eq!(project.bounded_transition_duration(1, 1000), None);
        assert_eq!(project.bounded_transition_duration(1, 90_000), Some(6006));
    }

    #[test]
    fn short_cut_is_skipped_for_all_but_can_be_cleared_explicitly() {
        let mut project = ProjectManifest::new("short", 0.16, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project
            .apply_edit(EditOperation::Split {
                clip_id: "clip-screen".into(),
                timeline_ticks: 80_000,
            })
            .unwrap();
        let scope = cut_scope(&project.video_transition_cuts("track-screen").unwrap()[0]);
        assert!(project.plan_transition_edit(&scope, fade(300_000)).is_err());
        assert!(project.plan_transition_edit(&all(), fade(300_000)).is_err());
        assert_eq!(project.plan_transition_edit(&scope, None).unwrap().len(), 1);
    }

    #[test]
    fn scoped_contract_round_trips_and_rejects_unknown_fields() {
        let operation = EditOperation::SetTransitions {
            scope: all(),
            transition: fade(300_000),
        };
        let json = serde_json::to_string(&operation).unwrap();
        assert_eq!(
            serde_json::from_str::<EditOperation>(&json).unwrap(),
            operation
        );
        assert!(
            serde_json::from_str::<VideoFilterScope>(
                r#"{"scope":"clip","track_id":"track-screen","clip_id":"clip-screen","all":true}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<TransitionEditScope>(
                r#"{"scope":"all_cuts","track_id":"track-screen","from_clip_id":"ignored"}"#
            )
            .is_err()
        );
        assert!(
            EditOperation::SetTransition {
                clip_id: "clip-screen".into(),
                transition: None
            }
            .is_video_transition_edit()
        );
        assert!(!EditOperation::ResetVideoAdjustments.is_video_transition_edit());
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedVideoFilterScope {
    pub owner: VideoFilterScope,
    /// Current affected set only; this is not the persisted effect owner.
    pub clip_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "snake_case", deny_unknown_fields)]
pub enum TransitionEditScope {
    Cut {
        track_id: String,
        from_clip_id: String,
        to_clip_id: String,
    },
    AllCuts {
        track_id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoCut {
    pub track_id: String,
    pub from_clip_id: String,
    pub to_clip_id: String,
    pub at_ticks: u64,
    pub maximum_duration_ticks: u64,
}

impl ProjectManifest {
    pub fn scoped_video_adjustments(&self, scope: &VideoFilterScope) -> Result<VideoAdjustments, ProjectEditError> {
        self.resolve_video_filter_scope(scope)?;
        let track_id=match scope {VideoFilterScope::Clip {track_id,..}|VideoFilterScope::Track {track_id}=>track_id};
        // The current adjustment compositor processes the main video track.
        // Other video targets are resolvable, but not writable until rendered.
        if !self.tracks.iter().any(|track|&track.id==track_id && track.kind==TrackKind::Screen) {
            return Err(ProjectEditError::AdjustmentNotSupported);
        }
        Ok(match scope {
            VideoFilterScope::Track {..}=>self.video_adjustments,
            VideoFilterScope::Clip {clip_id,..}=>self.clip_video_adjustments.get(clip_id).copied().unwrap_or_default(),
        })
    }

    pub fn replace_scoped_video_adjustments(&mut self, scope:&VideoFilterScope, settings:VideoAdjustments) -> Result<(),ProjectEditError> {
        self.scoped_video_adjustments(scope)?;
        if !settings.valid(){return Err(ProjectEditError::AdjustmentNotSupported);}
        match scope {
            VideoFilterScope::Track {..}=>self.video_adjustments=settings,
            VideoFilterScope::Clip {clip_id,..}=>{
                if settings.neutral(){self.clip_video_adjustments.remove(clip_id);}
                else{self.clip_video_adjustments.insert(clip_id.clone(),settings);}
            }
        }
        Ok(())
    }
    pub fn minimum_transition_ticks(&self) -> u64 {
        u64::from(self.timebase.ticks_per_second)
            .div_ceil(20)
            .max(1)
    }

    pub fn resolve_video_filter_scope(
        &self,
        scope: &VideoFilterScope,
    ) -> Result<ResolvedVideoFilterScope, ProjectEditError> {
        let track_id = match scope {
            VideoFilterScope::Clip { track_id, .. } | VideoFilterScope::Track { track_id } => {
                track_id
            }
        };
        let track = self
            .tracks
            .iter()
            .find(|track| &track.id == track_id)
            .ok_or(ProjectEditError::TrackNotFound)?;
        if !matches!(track.kind, TrackKind::Screen | TrackKind::Media) {
            return Err(ProjectEditError::AdjustmentNotSupported);
        }
        let videos = self.assets.iter().filter(|asset|matches!(asset.kind,AssetKind::Video|AssetKind::Image) && !asset.is_element).map(|asset|asset.id.as_str()).collect::<HashSet<_>>();
        let clip_ids = match scope {
            VideoFilterScope::Clip { clip_id, .. } => {
                let clip = track
                    .clips
                    .iter()
                    .find(|clip| &clip.id == clip_id)
                    .ok_or(ProjectEditError::ClipNotFound)?;
                if !videos.contains(clip.asset_id.as_str()) {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                vec![clip.id.clone()]
            }
            VideoFilterScope::Track { .. } => {
                let ids = track
                    .clips
                    .iter()
                    .filter(|clip| videos.contains(clip.asset_id.as_str()))
                    .map(|clip| clip.id.clone())
                    .collect::<Vec<_>>();
                if ids.is_empty() {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                ids
            }
        };
        Ok(ResolvedVideoFilterScope {
            owner: scope.clone(),
            clip_ids,
        })
    }

    /// Stable processing order for future filter catalogs: clip, then track.
    /// This resolves ownership only; it does not flatten/merge effect settings.
    pub fn video_filter_passes(
        &self,
        track_id: &str,
        clip_id: &str,
    ) -> Result<[VideoFilterScope; 2], ProjectEditError> {
        let clip = VideoFilterScope::Clip {
            track_id: track_id.into(),
            clip_id: clip_id.into(),
        };
        self.resolve_video_filter_scope(&clip)?;
        Ok([
            clip,
            VideoFilterScope::Track {
                track_id: track_id.into(),
            },
        ])
    }

    /// Adjacent video/image cuts, in timeline order. Cut identities contain
    /// both neighbors, so a stale selection cannot apply to a different cut.
    pub fn video_transition_cuts(&self, track_id: &str) -> Result<Vec<VideoCut>, ProjectEditError> {
        let track = self
            .tracks
            .iter()
            .find(|track| track.id == track_id)
            .ok_or(ProjectEditError::TrackNotFound)?;
        if track.kind != TrackKind::Screen {
            return Err(ProjectEditError::TransitionNotSupported);
        }
        let videos = self.assets.iter()
            .filter(|asset|matches!(asset.kind,AssetKind::Video|AssetKind::Image) && !asset.is_element)
            .map(|asset|asset.id.as_str()).collect::<HashSet<_>>();
        let mut clips = track.clips.iter().collect::<Vec<_>>();
        clips.sort_by_key(|clip| clip.timeline_start_ticks);
        Ok(clips
            .windows(2)
            .filter_map(|pair| {
                let [from, to] = [pair[0], pair[1]];
                if from.timeline_start_ticks.checked_add(from.duration_ticks).and_then(|end|end.checked_add(from.transition_out.filter(|effect|effect.inserted).map_or(0,|effect|effect.duration_ticks)))
                    != Some(to.timeline_start_ticks)
                    || !videos.contains(from.asset_id.as_str())
                    || !videos.contains(to.asset_id.as_str())
                {
                    return None;
                }
                Some(VideoCut {
                    track_id: track_id.into(),
                    from_clip_id: from.id.clone(),
                    to_clip_id: to.id.clone(),
                    at_ticks: from.timeline_start_ticks + from.duration_ticks,
                    maximum_duration_ticks: from.duration_ticks.min(to.duration_ticks) / 2,
                })
            })
            .collect())
    }

    /// Frame-aligned duration no longer than the cut's safe overlap window.
    pub(crate) fn bounded_transition_duration(&self, requested: u64, maximum: u64) -> Option<u64> {
        if requested == 0
            || self.timebase.ticks_per_second == 0
            || self.frame_rate.numerator == 0
            || self.frame_rate.denominator == 0
        {
            return None;
        }
        let numerator = u128::from(self.frame_rate.numerator);
        let ticks_per_frame =
            u128::from(self.timebase.ticks_per_second) * u128::from(self.frame_rate.denominator);
        let minimum_ticks = u128::from(self.timebase.ticks_per_second).div_ceil(20);
        let minimum_frames = (minimum_ticks * numerator).div_ceil(ticks_per_frame).max(1);
        let maximum_frames = u128::from(maximum) * numerator / ticks_per_frame;
        if maximum_frames < minimum_frames {
            return None;
        }
        let frames = ((u128::from(requested) * numerator + ticks_per_frame/2) / ticks_per_frame)
            .clamp(minimum_frames, maximum_frames);
        let ticks = (frames * ticks_per_frame + numerator / 2) / numerator;
        u64::try_from(ticks)
            .ok()
            .filter(|ticks| *ticks > 0 && *ticks <= maximum)
    }

    pub fn plan_transition_edit(
        &self,
        scope: &TransitionEditScope,
        transition: Option<ClipTransition>,
    ) -> Result<Vec<EditOperation>, ProjectEditError> {
        if transition.is_some_and(|transition| transition.duration_ticks == 0) {
            return Err(ProjectEditError::TransitionNotSupported);
        }
        let track_id = match scope {
            TransitionEditScope::Cut { track_id, .. }
            | TransitionEditScope::AllCuts { track_id } => track_id,
        };
        let cuts = self.video_transition_cuts(track_id)?;
        let cuts = match scope {
            TransitionEditScope::Cut {
                from_clip_id,
                to_clip_id,
                ..
            } => vec![
                cuts.into_iter()
                    .find(|cut| &cut.from_clip_id == from_clip_id && &cut.to_clip_id == to_clip_id)
                    .ok_or(ProjectEditError::TransitionNotSupported)?,
            ],
            TransitionEditScope::AllCuts { .. } => cuts,
        };
        let mut operations = Vec::new();
        for cut in cuts {
            let bounded = match transition {
                None => None,
                Some(mut transition) => {
                    let Some(duration) = self.bounded_transition_duration(
                        transition.duration_ticks,
                        if transition.inserted {u64::from(self.timebase.ticks_per_second) * 10} else {cut.maximum_duration_ticks},
                    ) else {
                        if matches!(scope, TransitionEditScope::Cut { .. }) {
                            return Err(ProjectEditError::TransitionNotSupported);
                        }
                        continue;
                    };
                    transition.duration_ticks = duration;
                    Some(transition)
                }
            };
            operations.push(EditOperation::SetTransition {
                clip_id: cut.from_clip_id,
                transition: bounded,
            });
        }
        if operations.is_empty() {
            return Err(ProjectEditError::TransitionNotSupported);
        }
        Ok(operations)
    }
}
