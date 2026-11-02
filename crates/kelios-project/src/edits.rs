use super::*;

#[path = "edits/assets.rs"]
mod assets;
#[path = "edits/audio.rs"]
mod audio;
#[path = "edits/captions.rs"]
mod captions;
#[path = "edits/clip_timing.rs"]
mod clip_timing;
#[path = "edits/helpers.rs"]
mod helpers;
#[path = "edits/fit_captions.rs"]
mod fit_captions;
#[cfg(test)]
#[path = "edits/fit_captions_tests.rs"]
mod fit_captions_tests;
#[cfg(test)]
#[path = "edits/image_duration_tests.rs"]
mod image_duration_tests;
#[path = "edits/ranges.rs"]
mod ranges;
#[path = "edits/sidecars.rs"]
mod sidecars;
#[path = "edits/speed.rs"]
mod speed;
#[path = "edits/timeline_speed.rs"]
mod timeline_speed;
#[cfg(test)]
#[path = "edits/timeline_speed_tests.rs"]
mod timeline_speed_tests;
#[path = "edits/transition_speed.rs"]
mod transition_speed;
#[path = "edits/transcripts.rs"]
mod transcripts;
#[path = "edits/visual.rs"]
mod visual;
#[path = "edits/transitions.rs"]
mod transitions;
#[cfg(test)]
#[path = "edits/transition_isolation_tests.rs"]
mod transition_isolation_tests;
#[cfg(test)]
#[path = "edits/transition_timing_tests.rs"]
mod transition_timing_tests;

use helpers::*;

impl ProjectManifest {
    /// Applies an ordered group as one all-or-nothing in-memory transaction.
    /// Native callers must bound input and persist/publish only the final result.
    pub fn apply_edits(&mut self, operations: &[EditOperation]) -> Result<(), ProjectEditError> {
        if operations.is_empty() {
            return Ok(());
        }
        if operations.len() == 1 {
            return self.apply_edit(operations[0].clone());
        }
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
        if let Some(edits)=self.linked_caption_edits(&operation)? {return self.apply_edits(&edits);}
        let operation = self.linked_timing_edit(operation);
        let split_audio=if let EditOperation::Split{clip_id,..}=&operation {Some(clip_id.clone())}else{None};
        let copied_filter = match &operation {
            EditOperation::Split { clip_id, .. } | EditOperation::DuplicateVideo { clip_id } => {
                self.clip_video_adjustments.get(clip_id).copied()
            }
            _ => None,
        };
        let old_filter_ids = copied_filter.map(|_| {
            self.tracks
                .iter()
                .flat_map(|track| &track.clips)
                .map(|clip| clip.id.clone())
                .collect::<HashSet<_>>()
        });
        let audio_position_edit = match &operation {
            EditOperation::TrimStart { clip_id, .. }
            | EditOperation::TrimEnd { clip_id, .. }
            | EditOperation::Move { clip_id, .. }
                if self
                    .clip_position(clip_id)
                    .is_ok_and(|(track, _)| self.tracks[track].kind == TrackKind::Audio) =>
            {
                Some(clip_id.clone())
            }
            _ => None,
        };
        let trim_audio = audio_position_edit.is_some()
            && matches!(
                &operation,
                EditOperation::TrimStart { .. } | EditOperation::TrimEnd { .. }
            );
        let changes_extent = operation.changes_timeline_extent();
        let sync_recording_sidecars = self.edit_changes_screen_timing(&operation);
        let mut edited = self.clone();
        edited.apply_edit_unchecked(operation)?;
        if let (Some(settings), Some(old_ids)) = (copied_filter, old_filter_ids) {
            for clip in edited
                .tracks
                .iter()
                .filter(|track| track.kind == TrackKind::Screen)
                .flat_map(|track| &track.clips)
                .filter(|clip| !old_ids.contains(&clip.id))
            {
                edited
                    .clip_video_adjustments
                    .insert(clip.id.clone(), settings);
            }
        }
        if let Some(id) = audio_position_edit {
            let (track, index) = edited.clip_position(&id)?;
            let clip = &mut edited.tracks[track].clips[index];
            if trim_audio {
                let sum =
                    u128::from(clip.audio.fade_in_ticks) + u128::from(clip.audio.fade_out_ticks);
                if sum > u128::from(clip.duration_ticks) {
                    clip.audio.fade_in_ticks = (u128::from(clip.audio.fade_in_ticks)
                        * u128::from(clip.duration_ticks)
                        / sum) as u64;
                    clip.audio.fade_out_ticks = clip.duration_ticks - clip.audio.fade_in_ticks;
                }
            }
            let start = clip.timeline_start_ticks;
            let track_id = edited.tracks[track].id.clone();
            edited.validate_audio_track_move(&id, &track_id, start)?;
        }
        edited.sync_displaced_clip_links(self)?;
        if sync_recording_sidecars {
            edited.sync_recording_sidecars();
        }
        edited.normalize_clip_effects();
        edited.prune_clip_links();
        // Independent element/audio lanes are allocated on demand. Retire
        // empty lanes, but keep capture tracks and all original source assets.
        edited.tracks.retain(|track| {
            !matches!(track.kind, TrackKind::Stickers | TrackKind::Audio) || !track.clips.is_empty()
        });
        if edited
            .caption_voice_track_id
            .as_ref()
            .is_some_and(|id| !edited.tracks.iter().any(|t| &t.id == id))
        {
            edited.caption_voice_track_id = None;
        }
        let active_ids = edited
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .map(|c| c.id.as_str())
            .collect::<HashSet<_>>();
        edited
            .caption_voice_clip_ids
            .retain(|id| active_ids.contains(id.as_str()));
        edited
            .clip_video_adjustments
            .retain(|id, _| active_ids.contains(id.as_str()));
        if changes_extent {
            edited.refresh_edited_duration()?;
        }
        edited.retire_unused_voiceovers();
        edited.narration_guides.retain(|id,_|edited.assets.iter().any(|asset|&asset.id==id));
        if let Some(id)=split_audio {for sync in edited.caption_word_sync.values_mut().filter(|sync|sync.audio_clip_id==id){sync.outdated=true;}}
        let caption_ids=edited.transcripts.iter().flat_map(|track|&track.segments).map(|segment|segment.id.as_str()).collect::<HashSet<_>>();
        edited.caption_word_sync.retain(|id,_|caption_ids.contains(id.as_str()));
        edited.validate().map_err(ProjectEditError::InvalidResult)?;
        *self = edited;
        Ok(())
    }

    pub(super) fn apply_edit_unchecked(
        &mut self,
        operation: EditOperation,
    ) -> Result<(), ProjectEditError> {
        match operation {
            EditOperation::FitMediaToCaptions {clip_id,transcript_id,first_segment_id,last_segment_id,adjust_neighbors} => {
                self.fit_media_to_captions(&clip_id,&transcript_id,&first_segment_id,last_segment_id.as_deref(),adjust_neighbors)?;
            }
            EditOperation::SetTimelinePause {pause}=>self.set_timeline_pause(pause)?,
            EditOperation::RemoveTimelinePause {id}=>{
                let owned_tail=self.timeline_content_end_ticks().is_some_and(|end|end<self.duration_ticks)
                    &&self.timeline_pauses.iter().any(|pause|pause.at_ticks==self.duration_ticks);
                let index=self.timeline_pauses.iter().position(|pause|pause.id==id).ok_or(ProjectEditError::EditOutsideBounds)?;
                self.timeline_pauses.remove(index);
                if owned_tail {self.refresh_edited_duration()?;}
            }
            EditOperation::LinkClips { ids } => self.edit_clip_links(ids, true)?,
            EditOperation::UnlinkClips { ids } => self.edit_clip_links(ids, false)?,
            EditOperation::DeleteSelection { ids } => self.delete_selection(&ids)?,
            operation @ (EditOperation::SetTrackSpeed { .. }
            | EditOperation::SetClipSpeed { .. }) => self.apply_speed_edit(operation)?,
            operation @ (EditOperation::TrimStart { .. }
            | EditOperation::TrimEnd { .. }
            | EditOperation::Move { .. }
            | EditOperation::DuplicateVideo { .. }
            | EditOperation::DeleteClip { .. }
            | EditOperation::Split { .. }
            | EditOperation::StitchTrack { .. }) => self.apply_clip_timing_edit(operation)?,
            operation @ (EditOperation::TrimAudioToVideoEnd { .. }
            | EditOperation::DuplicateAudio { .. }
            | EditOperation::MoveAudioToTrack { .. }
            | EditOperation::SetAudio { .. }
            | EditOperation::SetAudioFades { .. }
            | EditOperation::PatchAudioFades { .. }
            | EditOperation::SetTrackMuted { .. }) => self.apply_audio_edit(operation)?,
            operation @ (EditOperation::PatchCameraLayout { .. }
            | EditOperation::SetDrawingDocument { .. }
            | EditOperation::ResetDrawingDocument { .. }
            | EditOperation::SetCrop { .. }
            | EditOperation::SetVisual { .. }
            | EditOperation::SetElementVisual { .. }
            | EditOperation::PatchElementVisual { .. }) => self.apply_visual_edit(operation)?,
            operation @ (EditOperation::DuplicateElement { .. }
            | EditOperation::MoveElementToTrack { .. }
            | EditOperation::AddAssetToTimeline { .. }
            | EditOperation::AppendAssetToVideoTrack { .. }) => {
                self.apply_assets_edit(operation)?
            }
            operation @ (EditOperation::SetCaptionsEnabled { .. }
            | EditOperation::SetCaptionStyle { .. }
            | EditOperation::SetCaptionHighlight { .. }
            | EditOperation::AddCaption { .. }
            | EditOperation::RemoveCaption { .. }
            | EditOperation::SetCaptionTiming { .. }
            | EditOperation::UpdateCaption { .. }) => self.apply_captions_edit(operation)?,
            operation @ (EditOperation::SetTranscriptSegmentText { .. }
            | EditOperation::SetTranscriptWordText { .. }
            | EditOperation::DeleteTranscriptWords { .. }) => {
                self.apply_transcripts_edit(operation)?
            }
            operation @ EditOperation::DeleteRange { .. } => self.apply_ranges_edit(operation)?,
            EditOperation::TransformSelection {
                ids,
                mode,
                delta_ticks,
            } => {
                self.transform_selection(&ids, mode, delta_ticks)?;
            }
            EditOperation::SetZoomOverride { zoom } => {
                if let Some(existing) = self.zoom_overrides.iter_mut().find(|v| v.id == zoom.id) {
                    *existing = zoom;
                } else {
                    self.zoom_overrides.push(zoom);
                }
                self.zoom_overrides.sort_by_key(|v| v.start_ticks);
            }
            EditOperation::RemoveZoomOverride { id } => {
                let index = self
                    .zoom_overrides
                    .iter()
                    .position(|v| v.id == id)
                    .ok_or(ProjectEditError::AdjustmentNotSupported)?;
                self.zoom_overrides.remove(index);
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
                transition,
            } => {
                self.set_clip_transition(&clip_id, transition)?;
            }
            EditOperation::SetScopedVideoAdjustment {
                scope,
                property,
                value,
            } => {
                let mut settings = self.scoped_video_adjustments(&scope)?;
                settings.set(property, value);
                self.replace_scoped_video_adjustments(&scope, settings)?;
            }
            EditOperation::SetScopedVideoAdjustments { scope, settings } => {
                self.replace_scoped_video_adjustments(&scope, settings)?
            }
            EditOperation::ResetScopedVideoAdjustments { scope } => {
                self.replace_scoped_video_adjustments(&scope, VideoAdjustments::default())?
            }
            EditOperation::SetVideoAdjustment { property, value } => {
                self.video_adjustments.set(property, value)
            }
            EditOperation::ResetVideoAdjustments => {
                self.video_adjustments = VideoAdjustments::default()
            }
            EditOperation::SetOutputCanvas { canvas } => {self.output_canvas = canvas;self.refresh_canvas_follow()?;},
            EditOperation::SetCanvasAmbient { settings } => self.output_canvas.ambient = settings,
            EditOperation::SetCanvasFraming { settings } => self.output_canvas.framing = settings,
            EditOperation::SetCanvasFollow { settings } => self.set_canvas_follow(settings)?,
            EditOperation::SetReelsLayout {layout} => {
                self.output_canvas.reels=layout;
                if !layout.is_standard() {self.output_canvas.aspect=OutputAspect::Portrait;}
            },
            EditOperation::SetCanvasPattern { settings } => {
                if settings.is_some() {
                    if self.canvas_pattern.is_none() {
                        self.output_canvas.background_rgb = 0;
                    }
                    self.output_canvas.ambient.mode = CanvasBackgroundMode::ImagePattern;
                } else if self.output_canvas.ambient.mode == CanvasBackgroundMode::ImagePattern {
                    self.output_canvas.ambient.mode = CanvasBackgroundMode::Color;
                }
                self.canvas_pattern = settings;
            }
            EditOperation::PatchOutputCanvas {
                aspect,
                background_rgb,
                padding_percent,
            } => {
                if let Some(aspect) = aspect {
                    self.output_canvas.aspect = aspect;
                }
                if let Some(rgb) = background_rgb {
                    self.output_canvas.background_rgb = rgb;
                }
                if let Some(padding) = padding_percent {
                    self.output_canvas.padding_percent = padding;
                    self.refresh_canvas_follow()?;
                }
            }
        }
        Ok(())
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
                if track.clips[index].transition_out.is_some_and(|effect| effect.inserted) {
                    let clip = &track.clips[index];
                    let end = clip.timeline_start_ticks.saturating_add(clip.duration_ticks);
                    let gap = clip.transition_out.unwrap().duration_ticks;
                    if !track.clips.get(index + 1).is_some_and(|next| next.timeline_start_ticks == end.saturating_add(gap)) {
                        track.clips[index].transition_out = None;
                    }
                    continue;
                }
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
                        transition.duration_ticks = transition
                            .duration_ticks
                            .clamp(minimum_transition_ticks, maximum);
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectEditError {
    CaptionFitRequiresImage,
    CaptionFitRange,
    CaptionFitLinked,
    CaptionFitOverlap,
    CaptionFitWouldRemoveClip,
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
    CanvasFollowUnavailable,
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
            Self::CaptionFitRequiresImage => formatter.write_str("Fit to captions requires an image on a media track."),
            Self::CaptionFitRange => formatter.write_str("Choose the first and last captions in timeline order."),
            Self::CaptionFitLinked => formatter.write_str("A clip that needs a timing change is linked. Unlink it first to fit independently."),
            Self::CaptionFitOverlap => formatter.write_str("The caption span overlaps neighboring media. Enable Adjust neighboring edges to fit it."),
            Self::CaptionFitWouldRemoveClip => formatter.write_str("Fitting this span would completely cover another clip. Choose a smaller caption span or move that clip first; no clips were removed."),
            Self::AudioTrackRequired => {
                formatter.write_str("imported audio can only move between imported audio tracks")
            }
            Self::AudioTrackOccupied => {
                formatter.write_str("there is not enough empty space in that audio track")
            }
            Self::AudioStartsAfterVideo => formatter
                .write_str("this audio starts after the video ends; move it earlier or delete it"),
            Self::ElementTrackRequired => {
                formatter.write_str("elements can only move between element tracks")
            }
            Self::ElementTrackOccupied => {
                formatter.write_str("there is not enough empty space in that element track")
            }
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
            Self::CanvasFollowUnavailable => formatter.write_str("Follow Activity requires retained Kelios recording clips with recorded mouse or typing-position data."),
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
