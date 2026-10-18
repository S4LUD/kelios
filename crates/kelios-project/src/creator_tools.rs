use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrandPreset {
    pub version: u32,
    pub name: String,
    pub canvas: OutputCanvas,
    pub caption_style: CaptionStyle,
    pub cursor_size_percent: u16,
    pub camera_mask: VisualMask,
    pub camera_composition: Option<CompositionRect>,
    pub export_quality: String,
}
impl BrandPreset {
    pub fn capture(
        name: String,
        project: &ProjectManifest,
        quality: String,
    ) -> Result<Self, String> {
        if project.output_canvas.ambient.mode == CanvasBackgroundMode::ImagePattern {
            return Err("Image patterns are saved with their project. Choose Color or Glass Video before saving a portable brand preset.".into());
        }
        let camera = project
            .tracks
            .iter()
            .find(|t| t.kind == TrackKind::Camera)
            .and_then(|t| t.clips.first());
        let preset = Self {
            version: 1,
            name,
            canvas: project.output_canvas,
            caption_style: project.caption_style,
            cursor_size_percent: project.cursor_size_percent,
            camera_mask: camera.map_or(VisualMask::Circle, |c| c.visual.mask),
            camera_composition: camera.and_then(|c| c.visual.composition),
            export_quality: quality,
        };
        preset.validate()?;
        Ok(preset)
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1
            || self.name.trim().is_empty()
            || self.name.len() > 80
            || self.name.chars().any(char::is_control)
            || !matches!(
                self.export_quality.as_str(),
                "standard" | "high" | "original"
            )
        {
            return Err("Invalid preset name, version or export quality.".into());
        }
        let mut project = ProjectManifest::new("preset-validation", 1., 30);
        project.output_canvas = self.canvas;
        project.cursor_size_percent = self.cursor_size_percent;
        project.add_recording_track(TrackKind::Camera, "camera.mp4");
        project.tracks[0].clips[0].visual.mask = self.camera_mask;
        project.tracks[0].clips[0].visual.composition = self.camera_composition;
        project.validate().map_err(|e| e.to_string())
    }
    pub fn preview(&self, project: &ProjectManifest) -> Result<ProjectManifest, String> {
        self.validate()?;
        let mut next = project.clone();
        next.output_canvas = self.canvas;
        next.caption_style = self.caption_style;
        next.cursor_size_percent = self.cursor_size_percent;
        for track in next
            .tracks
            .iter_mut()
            .filter(|t| t.kind == TrackKind::Camera)
        {
            for clip in &mut track.clips {
                clip.visual.mask = self.camera_mask;
                clip.visual.composition = self.camera_composition;
            }
        }
        next.validate().map_err(|e| e.to_string())?;
        Ok(next)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupCandidate {
    pub id: String,
    pub start_ticks: u64,
    pub end_ticks: u64,
    pub reason: String,
    pub text: String,
}
/// Suggestions, not a speech/silence classifier: no candidate is applied
/// automatically. Transcript gaps may be deliberate pauses or missing words.
pub fn cleanup_candidates(project: &ProjectManifest) -> Result<Vec<CleanupCandidate>, String> {
    project.validate().map_err(|e| e.to_string())?;
    let transcript = project
        .transcripts
        .first()
        .ok_or("Generate or import a timed transcript first.")?;
    let ticks = u64::from(project.timebase.ticks_per_second);
    let margin = ticks / 5;
    let minimum = ticks;
    let mut words = transcript
        .segments
        .iter()
        .flat_map(|s| &s.words)
        .collect::<Vec<_>>();
    words.sort_by_key(|w| w.start_ticks);
    let mut candidates = Vec::new();
    for pair in words.windows(2) {
        let a = pair[0].end_ticks.saturating_add(margin);
        let b = pair[1].start_ticks.saturating_sub(margin);
        if b > a && b - a >= minimum {
            candidates.push(CleanupCandidate {id:format!("pause-{a}-{b}"),start_ticks:a,end_ticks:b,
            reason:"Speech gap — may be an intentional pause or missing transcription. Preview before removing.".into(),text:format!("{} … {}",pair[0].text,pair[1].text)});
        }
    }
    let normalize = |text: String| {
        text.split_whitespace()
            .map(|word| {
                word.trim_matches(|c: char| !c.is_alphanumeric())
                    .to_lowercase()
            })
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    for pair in transcript.segments.windows(2) {
        let a = normalize(pair[0].text());
        let b = normalize(pair[1].text());
        if a == b
            && a.split_whitespace().count() >= 4
            && pair[1].start_ticks >= pair[0].end_ticks
            && pair[1].start_ticks - pair[0].end_ticks < ticks * 10
        {
            candidates.push(CleanupCandidate {
                id: format!("repeat-{}", pair[1].id),
                start_ticks: pair[1].start_ticks,
                end_ticks: pair[1].end_ticks,
                reason: "Repeated phrase — may be intentional. Preview before removing.".into(),
                text: pair[1].text(),
            });
        }
    }
    candidates.sort_by_key(|c| c.start_ticks);
    Ok(candidates)
}
pub fn cleanup_edits(
    candidates: &[CleanupCandidate],
    selected: &[String],
) -> Result<Vec<EditOperation>, String> {
    if selected.is_empty() {
        return Err("Select at least one reviewed suggestion.".into());
    }
    let mut ranges = Vec::new();
    for id in selected {
        let c = candidates
            .iter()
            .find(|c| &c.id == id)
            .ok_or("Cleanup suggestions changed. Review again.")?;
        ranges.push((c.start_ticks, c.end_ticks));
    }
    ranges.sort_unstable();
    ranges.dedup();
    let mut merged: Vec<(u64, u64)> = Vec::new();
    for (a, b) in ranges {
        if let Some(last) = merged.last_mut() {
            if a <= last.1 {
                last.1 = last.1.max(b);
                continue;
            }
        }
        merged.push((a, b));
    }
    Ok(merged
        .into_iter()
        .rev()
        .map(|(start_ticks, end_ticks)| EditOperation::DeleteRange {
            start_ticks,
            end_ticks,
        })
        .collect())
}
/// Initial cursor-led framing for social versions. Saved edits are untouched;
/// the UI must preview the result because cursor focus is not subject detection.
pub fn social_version(
    project: &ProjectManifest,
    aspect: OutputAspect,
    dimensions: &std::collections::HashMap<String, (u32, u32)>,
) -> Result<ProjectManifest, String> {
    let mut next = project.clone();
    next.output_canvas.aspect = aspect;
    next.output_canvas.padding_percent = 0;
    let focus = project
        .auto_zoom
        .as_ref()
        .and_then(|p| p.segments.first())
        .and_then(|s| s.focus.first())
        .map_or((5000., 5000.), |p| (f64::from(p.x), f64::from(p.y)));
    let ratio = match aspect {
        OutputAspect::Source => {
            return Ok(next);
        }
        OutputAspect::Wide => 16. / 9.,
        OutputAspect::Square => 1.,
        OutputAspect::Portrait => 9. / 16.,
    };
    for track in next
        .tracks
        .iter_mut()
        .filter(|t| matches!(t.kind, TrackKind::Screen | TrackKind::Media))
    {
        for clip in &mut track.clips {
            let Some(&(width, height)) = dimensions.get(&clip.asset_id) else {
                return Err("A video source has no usable dimensions.".into());
            };
            if width == 0 || height == 0 {
                return Err("Invalid source dimensions.".into());
            }
            let source = f64::from(width) / f64::from(height);
            if source > ratio {
                let retained = 10000. * ratio / source;
                let left = (focus.0 - retained / 2.)
                    .clamp(0., 10000. - retained)
                    .round() as u16;
                clip.visual.crop_left = clip.visual.crop_left.max(left);
                clip.visual.crop_right = clip
                    .visual
                    .crop_right
                    .max((10000. - retained).round() as u16 - left);
            } else {
                let retained = 10000. * source / ratio;
                let top = (focus.1 - retained / 2.)
                    .clamp(0., 10000. - retained)
                    .round() as u16;
                clip.visual.crop_top = clip.visual.crop_top.max(top);
                clip.visual.crop_bottom = clip
                    .visual
                    .crop_bottom
                    .max((10000. - retained).round() as u16 - top);
            }
        }
    }
    // Preserve camera placement but keep it within the new canvas. Caption
    // exporters already lay out text relative to the final canvas dimensions.
    for track in next
        .tracks
        .iter_mut()
        .filter(|t| t.kind == TrackKind::Camera)
    {
        for clip in &mut track.clips {
            if let Some(rect) = &mut clip.visual.composition {
                rect.width_milli = rect.width_milli.min(400);
                rect.height_milli = rect.height_milli.min(400);
                rect.x_milli = rect.x_milli.min(1000 - rect.width_milli);
                rect.y_milli = rect.y_milli.min(1000 - rect.height_milli);
            }
        }
    }
    next.validate().map_err(|e| {
        format!(
            "Social framing conflicts with existing crop edits: {e}. Adjust the source crop first."
        )
    })?;
    Ok(next)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presets_are_project_independent_and_only_change_a_clone() {
        let mut p = ProjectManifest::new("one", 2., 75);
        p.add_recording_track(TrackKind::Screen, "screen.mp4");
        let mut preset = BrandPreset::capture("Brand".into(), &p, "high".into()).unwrap();
        preset.canvas.background_rgb = 0x123456;
        let next = preset.preview(&p).unwrap();
        assert_ne!(next.output_canvas, p.output_canvas);
        assert_eq!(next.assets, p.assets);
        assert_eq!(next.tracks, p.tracks);
        preset.version = 2;
        assert!(preset.preview(&p).is_err());
    }
    #[test]
    fn reviewed_cleanup_is_explicit_and_reverse_ordered_for_sync() {
        let c = |id: &str, a, b| CleanupCandidate {
            id: id.into(),
            start_ticks: a,
            end_ticks: b,
            reason: "Review".into(),
            text: String::new(),
        };
        let candidates = vec![c("a", 100, 200), c("b", 150, 300), c("c", 500, 600)];
        assert!(cleanup_edits(&candidates, &[]).is_err());
        assert!(cleanup_edits(&candidates, &["missing".into()]).is_err());
        assert_eq!(
            cleanup_edits(&candidates, &["a".into(), "b".into(), "c".into()]).unwrap(),
            vec![
                EditOperation::DeleteRange {
                    start_ticks: 500,
                    end_ticks: 600
                },
                EditOperation::DeleteRange {
                    start_ticks: 100,
                    end_ticks: 300
                }
            ]
        );
    }
    #[test]
    fn social_crops_preserve_source_and_reject_unavailable_dimensions() {
        let mut p = ProjectManifest::new("social", 2., 30);
        p.add_recording_track(TrackKind::Screen, "screen.mp4");
        let sizes = std::collections::HashMap::from([("asset-screen".into(), (1920, 1080))]);
        for aspect in [
            OutputAspect::Wide,
            OutputAspect::Square,
            OutputAspect::Portrait,
        ] {
            let next = social_version(&p, aspect, &sizes).unwrap();
            assert_eq!(next.output_canvas.aspect, aspect);
            assert_eq!(next.assets, p.assets);
            assert_eq!(p.tracks[0].clips[0].visual.crop_left, 0);
            if aspect == OutputAspect::Portrait {
                assert!(next.tracks[0].clips[0].visual.crop_left > 0);
            }
        }
        assert!(
            social_version(&p, OutputAspect::Square, &std::collections::HashMap::new()).is_err()
        );
    }
    #[test]
    fn intentional_pauses_and_duplicate_phrases_remain_review_only() {
        let mut p = ProjectManifest::new("review", 20., 30);
        p.add_recording_track(TrackKind::Screen, "screen.mp4");
        let words = |prefix: &str, start: u64| {
            ["This", "is", "a", "test"]
                .into_iter()
                .enumerate()
                .map(|(i, text)| TranscriptWord {
                    id: format!("{prefix}-{i}"),
                    text: text.into(),
                    start_ticks: start + i as u64 * 200000,
                    end_ticks: start + (i as u64 + 1) * 200000,
                })
                .collect::<Vec<_>>()
        };
        p.transcripts.push(TranscriptTrack {
            id: "caption".into(),
            language: "en".into(),
            source_track_id: None,
            segments: vec![
                TranscriptSegment {
                    id: "first".into(),
                    start_ticks: 0,
                    end_ticks: 800000,
                    linked_media: false,
                    words: words("a", 0),
                },
                TranscriptSegment {
                    id: "second".into(),
                    start_ticks: 4000000,
                    end_ticks: 4800000,
                    linked_media: false,
                    words: words("b", 4000000),
                },
            ],
        });
        let before = p.clone();
        let suggestions = cleanup_candidates(&p).unwrap();
        assert_eq!(p, before);
        assert!(suggestions.iter().any(|c| c.id.starts_with("pause")));
        assert!(suggestions.iter().any(|c| c.id.starts_with("repeat")));
        assert!(suggestions.iter().all(|c| c.reason.contains("may be")));
        assert!(cleanup_edits(&suggestions, &[]).is_err());
        let selected = vec![suggestions[0].id.clone()];
        p.apply_edits(&cleanup_edits(&suggestions, &selected).unwrap())
            .unwrap();
        assert_eq!(p.assets, before.assets);
        p.validate().unwrap();
    }
}
