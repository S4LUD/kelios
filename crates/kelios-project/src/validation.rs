use super::*;

impl ProjectManifest {
    pub fn validate(&self) -> Result<(), ProjectValidationError> {
        self.validate_narration_guides()?;
        self.validate_timeline_pauses()?;
        if self.caption_highlight.color_rgb>0xffffff || self.caption_word_sync.len()>10_000
            || self.caption_word_sync.values().map(|sync|sync.words.len()).sum::<usize>()>100_000
            || self.caption_word_sync.values().map(|sync|sync.text.len()).sum::<usize>()>8*1024*1024
            || self.caption_word_sync.iter().any(|(id,sync)|id.len()>512 || !sync.valid()) {
            return Err(ProjectValidationError::InvalidTranscript);
        }
        if self.timeline_speed_milli.is_some_and(|speed|!matches!(speed,250|500|1000|2000|3000)) {
            return Err(ProjectValidationError::InvalidTrackSpeed);
        }
        if !(MIN_CURSOR_SIZE_PERCENT..=MAX_CURSOR_SIZE_PERCENT).contains(&self.cursor_size_percent) {
            return Err(ProjectValidationError::InvalidCursorSize);
        }
        if self.schema_version != CURRENT_SCHEMA_VERSION {
            return Err(ProjectValidationError::UnsupportedSchemaVersion(
                self.schema_version,
            ));
        }
        if self.project_id.trim().is_empty() {
            return Err(ProjectValidationError::EmptyProjectId);
        }
        if self.timebase.ticks_per_second == 0 {
            return Err(ProjectValidationError::InvalidTimebase);
        }
        if self.frame_rate.numerator == 0 || self.frame_rate.denominator == 0 {
            return Err(ProjectValidationError::InvalidFrameRate);
        }
        self.validate_editing_overlays()?;
        self.validate_clip_links()?;
        self.validate_canvas_follow()?;
        if !self.video_adjustments.valid() {
            return Err(ProjectValidationError::InvalidVideoAdjustments);
        }
        if self.clip_video_adjustments.iter().any(|(id,settings)| !settings.valid() || settings.neutral()
            || !self.tracks.iter().filter(|track|track.kind==TrackKind::Screen).flat_map(|track|&track.clips)
                .any(|clip|&clip.id==id && self.assets.iter().any(|asset|asset.id==clip.asset_id && matches!(asset.kind,AssetKind::Video|AssetKind::Image) && !asset.is_element))) {
            return Err(ProjectValidationError::InvalidVideoAdjustments);
        }
        if self.output_canvas.background_rgb > 0x00ff_ffff
            || self.output_canvas.padding_percent > 20
            || self.output_canvas.ambient.blur_percent > 100
            || self.output_canvas.ambient.dim_percent > 100
            || self.output_canvas.framing.x_percent > 100
            || self.output_canvas.framing.y_percent > 100
        {
            return Err(ProjectValidationError::InvalidOutputCanvas);
        }
        if (self.output_canvas.ambient.mode == CanvasBackgroundMode::ImagePattern && self.canvas_pattern.is_none())
            || self.canvas_pattern.as_ref().is_some_and(|pattern| {
                !(5..=30).contains(&pattern.size_percent) || pattern.spacing_percent > 100
                    || !self.assets.iter().any(|asset| asset.id == pattern.asset_id && asset.kind == AssetKind::Image)
            })
        {
            return Err(ProjectValidationError::InvalidOutputCanvas);
        }
        if self.element_designs.len() > self.assets.len() || self.element_designs.iter().any(|(id, design)| {
            !self.assets.iter().any(|asset| &asset.id == id && asset.kind == AssetKind::Image && asset.is_element && asset.generated)
                || !matches!(design.kind.as_str(), "text" | "rectangle" | "circle" | "arrow" | "star" | "callout" | "blur")
                || design.font_family.is_empty() || design.font_family.len() > 128 || design.font_family.chars().any(char::is_control)
                || design.text_size_percent == 0 || !design.text_style.is_valid()
                || design.text.as_ref().is_some_and(|text| text.chars().count() > 80 || text.lines().count()>4 || text.chars().any(|c|c.is_control() && !(design.kind=="text" && c=='\n')))
                || (design.kind == "text" && design.text.as_ref().is_none_or(|text| text.trim().is_empty()))
                || design.bounds.is_some_and(|[x,y,w,h]| w == 0 || h == 0 || u32::from(x)+u32::from(w)>10_000 || u32::from(y)+u32::from(h)>10_000)
        }) { return Err(ProjectValidationError::InvalidElementDesign); }
        let recording_duration = self
            .recording_source_asset_id
            .as_ref()
            .and_then(|owner| self.assets.iter().find(|asset| &asset.id == owner))
            .map_or(self.duration_ticks, |asset| {
                asset.duration_ticks.max(self.duration_ticks)
            });
        if self.interactions.len() > 1_000_000
            || self.interactions.iter().any(|event| {
                event.at_ticks > recording_duration || event.x > 10_000 || event.y > 10_000
            })
            || self
                .interactions
                .windows(2)
                .any(|pair| pair[0].at_ticks > pair[1].at_ticks)
        {
            return Err(ProjectValidationError::InvalidInteractions);
        }
        if let Some(plan) = &self.auto_zoom
            && (plan.algorithm_version != AUTO_ZOOM_ALGORITHM_VERSION
                || !plan.settings.enabled
                || plan.segments.len() > 100_000
                || plan
                    .segments
                    .windows(2)
                    .any(|pair| pair[0].end_ticks >= pair[1].start_ticks)
                || plan.segments.iter().any(|segment| {
                    segment.start_ticks > segment.enter_until_ticks
                        || segment.enter_until_ticks > segment.hold_until_ticks
                        || segment.hold_until_ticks > segment.end_ticks
                        || segment.end_ticks > recording_duration
                        || !(1_000..=4_000).contains(&segment.scale_milli)
                        || segment.focus_glide_ticks.is_some_and(|ticks| !(1..=2_400_000).contains(&ticks))
                        || segment.focus.is_empty()
                        || segment.framing.len() > 1_000_000
                        || segment.framing.windows(2).any(|pair| pair[0].at_ticks >= pair[1].at_ticks)
                        || segment.framing.iter().any(|point| point.at_ticks < segment.start_ticks
                            || point.at_ticks > segment.end_ticks || point.x > 10_000 || point.y > 10_000
                            || !(1000..=4000).contains(&point.scale_milli) || !(1..=2_400_000).contains(&point.glide_ticks))
                        || segment
                            .focus
                            .windows(2)
                            .any(|pair| pair[0].at_ticks >= pair[1].at_ticks)
                        || segment.focus.iter().any(|point| {
                            point.at_ticks < segment.start_ticks
                                || point.at_ticks > segment.end_ticks
                                || point.x > 10_000
                                || point.y > 10_000
                        })
                }))
        {
            return Err(ProjectValidationError::InvalidAutoZoomPlan);
        }

        let mut asset_ids = HashSet::new();
        for asset in &self.assets {
            if asset.id.is_empty() || !asset_ids.insert(asset.id.as_str()) {
                return Err(ProjectValidationError::DuplicateOrEmptyAssetId(
                    asset.id.clone(),
                ));
            }
            if !is_portable_relative_path(&asset.relative_path) {
                return Err(ProjectValidationError::UnsafeAssetPath(
                    asset.relative_path.clone(),
                ));
            }
            if (asset.is_element && asset.kind != AssetKind::Image)
                || (asset.generated && !asset.is_element && asset.kind!=AssetKind::Audio)
            {
                return Err(ProjectValidationError::InvalidElementAsset(
                    asset.id.clone(),
                ));
            }
            if let Some(waveform) = &asset.waveform
                && (asset.kind != AssetKind::Audio
                    || waveform.points_per_second == 0
                    || waveform.peaks.len() > MAX_WAVEFORM_POINTS)
            {
                return Err(ProjectValidationError::InvalidWaveform(asset.id.clone()));
            }
        }
        if self
            .recording_source_asset_id
            .as_ref()
            .is_some_and(|owner| !asset_ids.contains(owner.as_str()))
        {
            return Err(ProjectValidationError::InvalidRecordingSource);
        }

        let mut track_ids = HashSet::new();
        for (derived,original) in &self.original_audio_assets {
            if derived==original || !asset_ids.contains(derived.as_str()) || !asset_ids.contains(original.as_str()) {
                return Err(ProjectValidationError::InvalidRecordingSource);
            }
            let mut seen=HashSet::new();
            let mut current=derived;
            while let Some(next)=self.original_audio_assets.get(current) {
                if !seen.insert(current) {return Err(ProjectValidationError::InvalidRecordingSource);}
                current=next;
            }
        }
        let mut clip_ids = HashSet::new();
        for track in &self.tracks {
            if track.id.is_empty() || !track_ids.insert(track.id.as_str()) {
                return Err(ProjectValidationError::DuplicateOrEmptyTrackId(
                    track.id.clone(),
                ));
            }
            for clip in &track.clips {
                if clip.id.is_empty() || !clip_ids.insert(clip.id.as_str()) {
                    return Err(ProjectValidationError::DuplicateOrEmptyClipId(
                        clip.id.clone(),
                    ));
                }
                if clip.duration_ticks == 0 {
                    return Err(ProjectValidationError::EmptyClip(clip.id.clone()));
                }
                if !matches!(clip.speed_milli, 250 | 500 | 1_000 | 2_000 | 3_000)
                    || clip.source_duration_ticks() == 0
                {
                    return Err(ProjectValidationError::ClipOutsideAsset(clip.id.clone()));
                }
                if !asset_ids.contains(clip.asset_id.as_str()) {
                    return Err(ProjectValidationError::MissingAsset {
                        clip_id: clip.id.clone(),
                        asset_id: clip.asset_id.clone(),
                    });
                }
                let Some(timeline_end) = clip.timeline_start_ticks.checked_add(clip.duration_ticks)
                else {
                    return Err(ProjectValidationError::ClipTimeOverflow(clip.id.clone()));
                };
                if timeline_end > self.duration_ticks {
                    return Err(ProjectValidationError::ClipOutsideTimeline(clip.id.clone()));
                }
                let Some(asset) = self.assets.iter().find(|asset| asset.id == clip.asset_id) else {
                    return Err(ProjectValidationError::MissingAsset {
                        clip_id: clip.id.clone(),
                        asset_id: clip.asset_id.clone(),
                    });
                };
                if !track.kind.supports_asset_kind(asset.kind) {
                    return Err(ProjectValidationError::TrackAssetKindMismatch {
                        track_id: track.id.clone(),
                        asset_id: asset.id.clone(),
                    });
                }
                if asset.kind == AssetKind::Image
                    && (track.kind == TrackKind::Stickers) != asset.is_element
                {
                    return Err(ProjectValidationError::TrackAssetKindMismatch {
                        track_id: track.id.clone(),
                        asset_id: asset.id.clone(),
                    });
                }
                let Some(source_end) = clip
                    .source_start_ticks
                    .checked_add(clip.source_duration_ticks())
                else {
                    return Err(ProjectValidationError::ClipTimeOverflow(clip.id.clone()));
                };
                if asset.kind != AssetKind::Image && source_end > asset.duration_ticks {
                    return Err(ProjectValidationError::ClipOutsideAsset(clip.id.clone()));
                }
                let visual = clip.visual;
                if visual.region_blur.is_some_and(|blur| {
                    track.kind!=TrackKind::Stickers || asset.kind!=AssetKind::Image
                        || !(1..=1000).contains(&visual.scale_milli) || !(1..=1000).contains(&blur.height_milli)
                        || !(1..=100).contains(&blur.strength_percent)
                        || visual.opacity_milli!=1000 || visual.rotation_milli_degrees!=0
                        || visual.entrance_animation!=ElementAnimation::None || visual.exit_animation!=ElementAnimation::None
                        || visual.composition.is_some() || visual.mask!=VisualMask::None
                        || visual.crop_left!=0 || visual.crop_top!=0 || visual.crop_right!=0 || visual.crop_bottom!=0
                }) {
                    return Err(ProjectValidationError::InvalidVisualAdjustment(clip.id.clone()));
                }
                if u32::from(visual.crop_left) + u32::from(visual.crop_right) >= 10_000
                    || u32::from(visual.crop_top) + u32::from(visual.crop_bottom) >= 10_000
                    || !(-100_000..=100_000).contains(&visual.position_x_milli)
                    || !(-100_000..=100_000).contains(&visual.position_y_milli)
                    || if track.kind == TrackKind::Stickers { visual.scale_milli == 0 } else { !(100..=10_000).contains(&visual.scale_milli) }
                    || visual.opacity_milli > 1_000
                {
                    return Err(ProjectValidationError::InvalidVisualAdjustment(
                        clip.id.clone(),
                    ));
                }
                if visual.composition.is_some_and(|rect| {
                    rect.width_milli == 0
                        || rect.height_milli == 0
                        || u32::from(rect.x_milli) + u32::from(rect.width_milli) > 1_000
                        || u32::from(rect.y_milli) + u32::from(rect.height_milli) > 1_000
                }) {
                    return Err(ProjectValidationError::InvalidVisualAdjustment(
                        clip.id.clone(),
                    ));
                }
                if !(-360_000..=360_000).contains(&visual.rotation_milli_degrees)
                    || ((!matches!(visual.entrance_animation, ElementAnimation::None)
                        || !matches!(visual.exit_animation, ElementAnimation::None))
                        && (visual.animation_duration_ticks == 0
                            || visual.animation_duration_ticks > clip.duration_ticks))
                {
                    return Err(ProjectValidationError::InvalidVisualAdjustment(
                        clip.id.clone(),
                    ));
                }
                if let Some(transition) = clip.transition_out {
                    let next_clip = (track.kind == TrackKind::Screen)
                        .then(|| {
                            track.clips.iter().find(|next| {
                                next.timeline_start_ticks
                                    == clip
                                        .timeline_start_ticks
                                        .saturating_add(clip.duration_ticks)
                                        .saturating_add(if transition.inserted {transition.duration_ticks} else {0})
                            })
                        })
                        .flatten();
                    if next_clip.is_none()
                        || transition.speed_base_duration_ticks == Some(0)
                        || transition.duration_ticks < self.minimum_transition_ticks()
                        || if transition.inserted {
                            transition.duration_ticks > u64::from(self.timebase.ticks_per_second) * 10
                        } else {
                            transition.duration_ticks > clip.duration_ticks / 2
                                || transition.duration_ticks > next_clip.map(|next| next.duration_ticks / 2).unwrap_or(0)
                        }
                    {
                        return Err(ProjectValidationError::InvalidTransition(clip.id.clone()));
                    }
                }
                if clip.audio.gain_milli > 4_000
                    || clip.audio.fade_in_ticks > clip.duration_ticks
                    || clip.audio.fade_out_ticks > clip.duration_ticks
                    || clip
                        .audio
                        .fade_in_ticks
                        .saturating_add(clip.audio.fade_out_ticks)
                        > clip.duration_ticks
                {
                    return Err(ProjectValidationError::InvalidAudioAdjustment(
                        clip.id.clone(),
                    ));
                }
            }
        }
        let mut transcript_ids = HashSet::new();
        let mut transcript_segment_ids = HashSet::new();
        let mut transcript_word_ids = HashSet::new();
        let mut total_words = 0usize;
        if self.transcripts.len() > 32 || (self.captions_enabled && self.transcripts.is_empty()) {
            return Err(ProjectValidationError::InvalidTranscript);
        }
        for transcript in &self.transcripts {
            if transcript.id.is_empty()
                || !transcript_ids.insert(transcript.id.as_str())
                || transcript.language.trim().is_empty()
                || transcript.language.len() > 64
                || transcript.segments.len() > 100_000
                || transcript
                    .source_track_id
                    .as_ref()
                    .is_some_and(|id| !track_ids.contains(id.as_str()))
                || transcript
                    .segments
                    .windows(2)
                    .any(|pair| pair[0].end_ticks > pair[1].start_ticks)
            {
                return Err(ProjectValidationError::InvalidTranscript);
            }
            for segment in &transcript.segments {
                if segment.id.is_empty()
                    || !transcript_segment_ids.insert(segment.id.as_str())
                    || segment.start_ticks >= segment.end_ticks
                    || segment.end_ticks > self.duration_ticks
                    || segment.words.is_empty()
                    || segment
                        .words
                        .windows(2)
                        .any(|pair| pair[0].end_ticks > pair[1].start_ticks)
                {
                    return Err(ProjectValidationError::InvalidTranscript);
                }
                total_words = total_words.saturating_add(segment.words.len());
                if total_words > 1_000_000 {
                    return Err(ProjectValidationError::InvalidTranscript);
                }
                for word in &segment.words {
                    if word.id.is_empty()
                        || !transcript_word_ids.insert(word.id.as_str())
                        || word.text.trim().is_empty()
                        || word.text.len() > 512
                        || word.start_ticks < segment.start_ticks
                        || word.start_ticks >= word.end_ticks
                        || word.end_ticks > segment.end_ticks
                    {
                        return Err(ProjectValidationError::InvalidTranscript);
                    }
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectValidationError {
    InvalidTrackSpeed,
    InvalidCursorSize,
    UnsupportedSchemaVersion(u32),
    EmptyProjectId,
    InvalidTimebase,
    InvalidFrameRate,
    InvalidOutputCanvas,
    InvalidElementDesign,
    InvalidVideoAdjustments,
    InvalidInteractions,
    InvalidAutoZoomPlan,
    InvalidEditingOverlay,
    InvalidRecordingSource,
    DuplicateOrEmptyAssetId(String),
    DuplicateOrEmptyTrackId(String),
    DuplicateOrEmptyClipId(String),
    EmptyClip(String),
    UnsafeAssetPath(String),
    InvalidWaveform(String),
    InvalidElementAsset(String),
    MissingAsset { clip_id: String, asset_id: String },
    TrackAssetKindMismatch { track_id: String, asset_id: String },
    ClipTimeOverflow(String),
    ClipOutsideTimeline(String),
    ClipOutsideAsset(String),
    InvalidVisualAdjustment(String),
    InvalidAudioAdjustment(String),
    InvalidTransition(String),
    InvalidClipLinks,
    InvalidTimelinePause,
    InvalidTranscript,
}

impl std::fmt::Display for ProjectValidationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidTrackSpeed=>formatter.write_str("whole-track speed is outside supported values"),
            Self::InvalidCursorSize => formatter.write_str("cursor size must be between 50 and 200 percent"),
            Self::UnsupportedSchemaVersion(version) => {
                write!(formatter, "unsupported project schema version {version}")
            }
            Self::EmptyProjectId => formatter.write_str("project ID is empty"),
            Self::InvalidTimebase => formatter.write_str("timeline timebase must be non-zero"),
            Self::InvalidFrameRate => formatter.write_str("frame rate must be non-zero"),
            Self::InvalidOutputCanvas => formatter.write_str("output canvas settings are invalid"),
            Self::InvalidElementDesign => formatter.write_str("element text or font settings are invalid"),
            Self::InvalidVideoAdjustments => formatter.write_str("video adjustments are outside supported ranges"),
            Self::InvalidInteractions => formatter.write_str("interaction metadata is invalid"),
            Self::InvalidAutoZoomPlan => formatter.write_str("Auto-Zoom plan is invalid"),
            Self::InvalidEditingOverlay => formatter.write_str("zoom or drawing edits are invalid"),
            Self::InvalidRecordingSource => {
                formatter.write_str("recording metadata source asset is unavailable")
            }
            Self::DuplicateOrEmptyAssetId(id) => write!(formatter, "invalid asset ID `{id}`"),
            Self::DuplicateOrEmptyTrackId(id) => write!(formatter, "invalid track ID `{id}`"),
            Self::DuplicateOrEmptyClipId(id) => write!(formatter, "invalid clip ID `{id}`"),
            Self::EmptyClip(id) => write!(formatter, "clip `{id}` has no duration"),
            Self::UnsafeAssetPath(path) => write!(formatter, "unsafe asset path `{path}`"),
            Self::InvalidWaveform(id) => write!(formatter, "invalid waveform for asset `{id}`"),
            Self::InvalidElementAsset(id) => {
                write!(formatter, "element asset `{id}` is not an image")
            }
            Self::MissingAsset { clip_id, asset_id } => {
                write!(
                    formatter,
                    "clip `{clip_id}` references missing asset `{asset_id}`"
                )
            }
            Self::TrackAssetKindMismatch { track_id, asset_id } => write!(
                formatter,
                "track `{track_id}` cannot contain asset `{asset_id}` of that media type"
            ),
            Self::ClipTimeOverflow(id) => write!(formatter, "clip `{id}` time range overflows"),
            Self::ClipOutsideTimeline(id) => {
                write!(formatter, "clip `{id}` extends beyond the project timeline")
            }
            Self::ClipOutsideAsset(id) => {
                write!(formatter, "clip `{id}` extends beyond its source asset")
            }
            Self::InvalidVisualAdjustment(id) => {
                write!(formatter, "clip `{id}` has invalid visual adjustments")
            }
            Self::InvalidAudioAdjustment(id) => {
                write!(formatter, "clip `{id}` has invalid audio adjustments")
            }
            Self::InvalidTransition(id) => {
                write!(formatter, "clip `{id}` has an invalid transition")
            }
            Self::InvalidTranscript => formatter.write_str("transcript timing or text is invalid"),
            Self::InvalidClipLinks => formatter.write_str("clip links must contain distinct existing clips or captions"),
            Self::InvalidTimelinePause => formatter.write_str("timeline pauses need unique positions, valid durations and distinct IDs"),
        }
    }
}

impl std::error::Error for ProjectValidationError {}

fn is_portable_relative_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.starts_with('\\') {
        return false;
    }
    if path.len() >= 2 && path.as_bytes()[1] == b':' {
        return false;
    }
    !path
        .split(['/', '\\'])
        .any(|component| component.is_empty() || component == "." || component == "..")
}
