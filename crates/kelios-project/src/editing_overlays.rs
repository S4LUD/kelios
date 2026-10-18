use super::*;

/// A constant-focus zoom in the ORIGINAL recording's source clock.
/// Scale 1000 suppresses automatic zoom in this range. Removing the override
/// restores automatic behavior. Half-open source ranges may touch, not overlap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ZoomOverride {
    pub id: String,
    pub start_ticks: u64,
    pub end_ticks: u64,
    pub enter_ticks: u64,
    pub exit_ticks: u64,
    pub scale_milli: u16,
    pub focus_x: u16,
    pub focus_y: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawingDocumentOverride {
    pub asset_id: String,
    pub document: AnnotationDocument,
}

impl ProjectManifest {
    pub fn drawing_document(&self, asset_id: &str) -> Option<&AnnotationDocument> {
        self.drawing_documents
            .iter()
            .find(|v| v.asset_id == asset_id)
            .map(|v| &v.document)
    }

    pub(crate) fn validate_editing_overlays(&self) -> Result<(), ProjectValidationError> {
        let invalid = ProjectValidationError::InvalidEditingOverlay;
        let owner = self
            .recording_source_asset_id
            .as_ref()
            .and_then(|id| self.assets.iter().find(|a| &a.id == id));
        let mut ids = HashSet::new();
        if self.zoom_overrides.len() > 256
            || self.zoom_overrides.iter().any(|v| {
                v.id.is_empty()
                    || v.id.len() > 128
                    || !ids.insert(&v.id)
                    || v.start_ticks >= v.end_ticks
                    || owner.is_none_or(|a| v.end_ticks > a.duration_ticks)
                    || v.enter_ticks
                        .checked_add(v.exit_ticks)
                        .is_none_or(|sum| sum > v.end_ticks - v.start_ticks)
                    || !(1000..=4000).contains(&v.scale_milli)
                    || v.focus_x > 10000
                    || v.focus_y > 10000
            })
            || self
                .zoom_overrides
                .windows(2)
                .any(|pair| pair[0].end_ticks > pair[1].start_ticks)
        {
            return Err(invalid);
        }
        let mut ids = HashSet::new();
        if self.drawing_documents.len() > 64 {
            return Err(invalid);
        }
        for entry in &self.drawing_documents {
            let Some(asset) = self
                .assets
                .iter()
                .find(|a| a.id == entry.asset_id && a.kind == AssetKind::Annotations)
            else {
                return Err(invalid);
            };
            let doc = &entry.document;
            if !ids.insert(&entry.asset_id)
                || doc.version != 1
                || doc.snapshots.len() > 1024
                || doc
                    .snapshots
                    .windows(2)
                    .any(|p| p[0].at_ticks >= p[1].at_ticks)
            {
                return Err(invalid);
            }
            let mut total_points = 0usize;
            for s in &doc.snapshots {
                let view = s.view_box;
                if s.at_ticks > asset.duration_ticks
                    || view.width == 0
                    || view.height == 0
                    || u32::from(view.x) + u32::from(view.width) > 10000
                    || u32::from(view.y) + u32::from(view.height) > 10000
                    || (AnnotationScene {
                        revision: 0,
                        strokes: s.strokes.clone(),
                    })
                    .validate()
                    .is_err()
                {
                    return Err(invalid);
                }
                let mut stroke_ids = HashSet::new();
                if s.strokes.iter().any(|stroke| !stroke_ids.insert(stroke.id)) {
                    return Err(invalid);
                }
                total_points += s
                    .strokes
                    .iter()
                    .map(|stroke| stroke.points.len())
                    .sum::<usize>();
                if total_points > 65536 {
                    return Err(invalid);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn edited_timeline_auto_zoom(&self) -> Option<AutoZoomPlan> {
        if self.auto_zoom.is_none() && self.zoom_overrides.is_empty() {
            return None;
        }
        let settings = self
            .auto_zoom
            .as_ref()
            .map(|p| p.settings)
            .unwrap_or_default();
        let mut plan = AutoZoomPlan {
            algorithm_version: AUTO_ZOOM_ALGORITHM_VERSION,
            settings,
            segments: Vec::new(),
        };
        if self.auto_zoom.is_some() {
            let interactions = self.timeline_recording_interactions();
            let mut clips = self
                .tracks
                .iter()
                .filter(|t| t.kind == TrackKind::Screen)
                .flat_map(|t| &t.clips)
                .filter(|c| Some(&c.asset_id) == self.recording_source_asset_id.as_ref())
                .collect::<Vec<_>>();
            clips.sort_by_key(|c| c.timeline_start_ticks);
            // Adjacent recording clips at the same speed retain one continuous
            // activity plan. Gaps, imported media and speed boundaries stop it.
            let mut runs: Vec<(u64, u64, u16)> = Vec::new();
            for clip in clips {
                let start = clip.timeline_start_ticks;
                let end = start.saturating_add(clip.duration_ticks);
                if start >= end {
                    continue;
                }
                if let Some(last) = runs.last_mut()
                    && last.1 == start
                    && last.2 == clip.speed_milli
                {
                    last.1 = end;
                } else {
                    runs.push((start, end, clip.speed_milli));
                }
            }
            for (start, end, speed) in runs {
                let first = interactions.partition_point(|e| e.at_ticks < start);
                let last = interactions.partition_point(|e| e.at_ticks < end);
                let mut events = interactions[first..last]
                    .iter()
                    .map(|e| InteractionEvent {
                        at_ticks: e.at_ticks - start,
                        ..*e
                    })
                    .collect::<Vec<_>>();
                if let Some(gate)=interactions[..first].iter().rev().find(|event|event.kind.smart_zoom_state().is_some()) {
                    events.insert(0,InteractionEvent {at_ticks:0,..*gate});
                }
                if let Some(generated) =
                    AutoZoomPlan::generate_for_speed(settings, &events, end - start, speed)
                {
                    for mut segment in generated.segments {
                        segment.start_ticks = segment.start_ticks.saturating_add(start);
                        segment.enter_until_ticks = segment.enter_until_ticks.saturating_add(start);
                        segment.hold_until_ticks = segment.hold_until_ticks.saturating_add(start);
                        segment.end_ticks = segment.end_ticks.saturating_add(start);
                        for point in &mut segment.focus {
                            point.at_ticks = point.at_ticks.saturating_add(start);
                        }
                        for point in &mut segment.framing { point.at_ticks = point.at_ticks.saturating_add(start); }
                        plan.segments.push(segment);
                    }
                }
            }
        }
        // Missing automatic settings means automatic zoom is off, not an
        // invitation to generate it when adding a manual correction.
        let owner = self.recording_source_asset_id.as_ref();
        for clip in self
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Screen)
            .flat_map(|t| &t.clips)
            .filter(|c| Some(&c.asset_id) == owner)
        {
            let clip_end = clip
                .source_start_ticks
                .saturating_add(clip.source_duration_ticks());
            for zoom in &self.zoom_overrides {
                let start = zoom.start_ticks.max(clip.source_start_ticks);
                let end = zoom.end_ticks.min(clip_end);
                if start >= end {
                    continue;
                }
                let map = |source: u64| {
                    clip.timeline_start_ticks
                        + clip.timeline_offset_at(source - clip.source_start_ticks)
                };
                let (start_t, end_t) = (map(start), map(end));
                if start_t >= end_t {
                    continue;
                }
                // A manual range replaces any intersecting generated block;
                // no overlapping zoom transforms or compounded scale exist.
                plan.segments
                    .retain(|s| s.end_ticks <= start_t || s.start_ticks >= end_t);
                if zoom.scale_milli == 1000 {
                    continue;
                }
                plan.segments.push(AutoZoomSegment {
                    start_ticks: start_t,
                    end_ticks: end_t,
                    enter_until_ticks: map((zoom.start_ticks + zoom.enter_ticks).clamp(start, end)),
                    hold_until_ticks: map((zoom.end_ticks - zoom.exit_ticks).clamp(start, end)),
                    scale_milli: zoom.scale_milli,
                    focus_glide_ticks: None,
                    framing: Vec::new(),
                    focus: vec![AutoZoomFocusPoint {
                        at_ticks: start_t,
                        x: zoom.focus_x,
                        y: zoom.focus_y,
                    }],
                });
            }
        }
        plan.segments.sort_by_key(|s| s.start_ticks);
        (!plan.segments.is_empty()).then_some(plan)
    }
}
