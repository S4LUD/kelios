use super::*;

/// Presentation-only clock. Inserted held intervals collapse to their cut;
/// ordinary gaps and every persisted media/source time remain unchanged.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct TimelineTimeMap {
    pub(crate) duration: u64,
    pub(crate) ticks_per_second: u32,
    intervals: Vec<(u64, u64)>,
}

impl TimelineTimeMap {
    pub(crate) fn new(project: &ProjectManifest) -> Self {
        let mut intervals = project
            .tracks
            .iter()
            .filter(|track| track.kind == TrackKind::Screen)
            .flat_map(|track| &track.clips)
            .filter_map(|clip| {
                let effect = clip.transition_out.filter(|effect| effect.inserted)?;
                let start = clip
                    .timeline_start_ticks
                    .saturating_add(clip.duration_ticks);
                let end = start
                    .saturating_add(effect.duration_ticks)
                    .min(project.duration_ticks);
                (start < end).then_some((start, end))
            })
            .collect::<Vec<_>>();
        intervals.sort_unstable();
        let mut merged: Vec<(u64, u64)> = Vec::new();
        for (start, end) in intervals {
            if let Some(last) = merged.last_mut().filter(|last| start <= last.1) {
                last.1 = last.1.max(end);
            } else {
                merged.push((start, end));
            }
        }
        Self {
            duration: project.duration_ticks,
            ticks_per_second: project.timebase.ticks_per_second.max(1),
            intervals: merged,
        }
    }
    pub(crate) fn display(&self, tick: u64) -> u64 {
        tick.saturating_sub(
            self.intervals
                .iter()
                .map(|&(start, end)| tick.min(end).saturating_sub(start))
                .sum::<u64>(),
        )
    }
    pub(crate) fn display_duration(&self) -> u64 {
        self.display(self.duration).max(1)
    }
    pub(crate) fn span(&self, start: u64, duration: u64) -> (u64, u64) {
        let left = self.display(start);
        (
            left,
            self.display(start.saturating_add(duration))
                .saturating_sub(left),
        )
    }
    /// Visible real-clock portions of a span. Use separate drawing paths across
    /// collapsed holds: samples played inside them have no horizontal extent.
    pub(crate) fn visible_spans(&self, start: u64, duration: u64) -> Vec<(u64, u64)> {
        let end = start.saturating_add(duration);
        let mut cursor = start;
        let mut spans = Vec::new();
        for &(left, right) in &self.intervals {
            if right <= cursor { continue; }
            if left >= end { break; }
            if cursor < left { spans.push((cursor, left.min(end))); }
            cursor = cursor.max(right).min(end);
        }
        if cursor < end { spans.push((cursor, end)); }
        spans
    }
    pub(crate) fn percent(&self, tick: u64) -> f64 {
        self.display(tick) as f64 * 100.0 / self.display_duration() as f64
    }
    pub(crate) fn percent_seconds(&self, seconds: f64) -> f64 {
        let tick = (seconds.max(0.0) * f64::from(self.ticks_per_second)).round() as u64;
        self.percent(tick).clamp(0.0, 100.0)
    }
    /// At a collapsed cut, ruler clicks seek to the start of its effect.
    pub(crate) fn timeline(&self, display: f64) -> f64 {
        let mut removed = 0.0;
        for &(start, end) in &self.intervals {
            if display <= start as f64 - removed {
                break;
            }
            removed += (end - start) as f64;
        }
        display + removed
    }
    pub(crate) fn seek_fraction(&self, fraction: f64) -> f64 {
        self.timeline(fraction * self.display_duration() as f64) / self.duration.max(1) as f64
    }
    pub(crate) fn drag_delta(&self, anchor: u64, dx: f64, width: f64) -> f64 {
        if dx == 0.0 || width <= 0.0 {
            return 0.0;
        }
        let display = self.display(anchor) as f64 + dx / width * self.display_duration() as f64;
        self.timeline(display) - anchor as f64
    }
    pub(crate) fn distance(&self, a: f64, b: f64) -> f64 {
        (self.display(a.max(0.0).round() as u64) as f64
            - self.display(b.max(0.0).round() as u64) as f64)
            .abs()
    }
}

// Live playback is imperative. Cache the renderer-owned map by its wire value,
// not by project ID (undo/reopen/speed changes may keep the same ID).
pub(crate) fn current_timeline_time_map() -> Option<std::rc::Rc<TimelineTimeMap>> {
    thread_local! {static CACHE:std::cell::RefCell<Option<(String,std::rc::Rc<TimelineTimeMap>)>>=const {std::cell::RefCell::new(None)};}
    let raw = web_sys::window()?
        .document()?
        .get_element_by_id("editor-timeline")?
        .get_attribute("data-timeline-time-map")?;
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((_, map)) = cache.as_ref().filter(|(key, _)| key == &raw) {
            return Some(map.clone());
        }
        let map = std::rc::Rc::new(serde_json::from_str::<TimelineTimeMap>(&raw).ok()?);
        *cache = Some((raw, map.clone()));
        Some(map)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn project() -> ProjectManifest {
        let mut p = ProjectManifest::new("stable-transition-layout", 3.0, 30);
        p.add_recording_track(TrackKind::Screen, "source.mp4");
        p.add_recording_track(TrackKind::Microphone, "microphone.wav");
        for at in [2_000_000, 1_000_000] {
            p.apply_edit(EditOperation::Split {
                clip_id: "clip-screen".into(),
                timeline_ticks: at,
            })
            .unwrap();
        }
        p
    }
    fn transition(duration: u64) -> EditOperation {
        EditOperation::SetTransitions {
            scope: kelios_project::TransitionEditScope::AllCuts {
                track_id: "track-screen".into(),
            },
            transition: Some(kelios_project::ClipTransition {
                kind: kelios_project::TransitionKind::Fade,
                duration_ticks: duration,
                inserted: true,
                speed_base_duration_ticks: None,
            }),
        }
    }
    fn layout(p: &ProjectManifest) -> Vec<(u64, u64)> {
        let map = TimelineTimeMap::new(p);
        p.tracks
            .iter()
            .flat_map(|track| &track.clips)
            .map(|clip| map.span(clip.timeline_start_ticks, clip.duration_ticks))
            .collect()
    }
    #[test]
    fn adding_changing_and_removing_transitions_never_moves_video_or_audio_cards() {
        let mut p = project();
        let original = p.clone();
        let before = layout(&p);
        for duration in [1_000_000, 2_000_000, 500_000] {
            p.apply_edit(transition(duration)).unwrap();
            let snapshot = p.clone();
            assert_eq!(layout(&p), before);
            assert_eq!(TimelineTimeMap::new(&p).display_duration(), 3_000_000);
            assert_eq!(p.duration_ticks, 3_000_000 + 2 * duration);
            assert_eq!(
                p, snapshot,
                "Presentation mapping must never mutate the project"
            );
        }
        p.apply_edit(EditOperation::SetTransitions {
            scope: kelios_project::TransitionEditScope::AllCuts {
                track_id: "track-screen".into(),
            },
            transition: None,
        })
        .unwrap();
        assert_eq!(layout(&p), before);
        assert_eq!(p.assets, original.assets);
        assert_eq!(p.duration_ticks, original.duration_ticks);
    }
    #[test]
    fn playhead_holds_at_each_marker_and_seeking_uses_the_real_playback_clock() {
        let mut p = project();
        p.apply_edit(transition(1_000_000)).unwrap();
        let map = TimelineTimeMap::new(&p);
        for tick in [1_000_000, 1_250_000, 1_999_999, 2_000_000] {
            assert_eq!(map.display(tick), 1_000_000);
        }
        for tick in [3_000_000, 3_500_000, 4_000_000] {
            assert_eq!(map.display(tick), 2_000_000);
        }
        assert_eq!(
            map.timeline(1_000_000.0),
            1_000_000.0,
            "Exact marker seeks start the effect"
        );
        assert_eq!(map.timeline(1_500_000.0), 2_500_000.0);
        assert_eq!(map.timeline(3_000_000.0), 5_000_000.0);
        assert_eq!(map.seek_fraction(0.5), 0.5);
        assert_eq!(map.percent_seconds(5.0), 100.0);
        assert_eq!(map.percent_seconds(1.1), map.percent_seconds(1.9));
        assert_eq!(
            map,
            serde_json::from_str(&serde_json::to_string(&map).unwrap()).unwrap()
        );
    }
    #[test]
    fn pointer_deltas_cross_collapsed_intervals_without_drifting_on_zero_motion() {
        let mut p = project();
        p.apply_edit(transition(1_000_000)).unwrap();
        let map = TimelineTimeMap::new(&p);
        assert_eq!(map.drag_delta(2_000_000, 0.0, 300.0), 0.0);
        assert_eq!(map.drag_delta(2_000_000, 50.0, 300.0), 500_000.0);
        assert_eq!(map.drag_delta(2_000_000, -50.0, 300.0), -1_500_000.0);
        assert_eq!(map.distance(1_000_000.0, 2_000_000.0), 0.0);
        assert_eq!(map.distance(2_000_000.0, 2_010_000.0), 10_000.0);
        let snapped=magnetic_snap_position_with_distance(2_010_000.0,0..=5_000_000,None,
            &[1_000_000,2_000_000],20_000.0,|_|true,|a,b|map.distance(a,b));
        assert_eq!(snapped,Some((2_000_000,2_000_000)),"Coincident cut edges must prefer the nearest real-time edge, not jump backwards across the effect");
    }
    #[test]
    fn regular_empty_space_is_not_collapsed_and_speed_changes_keep_marker_alignment() {
        let mut p = project();
        let map = TimelineTimeMap::new(&p);
        assert_eq!(map.display(2_500_000), 2_500_000);
        let mut with_gap = p.clone();
        with_gap.tracks[0].clips[2].timeline_start_ticks += 1_000_000;
        with_gap.duration_ticks += 1_000_000;
        let gap_map = TimelineTimeMap::new(&with_gap);
        assert_eq!(gap_map.display_duration(), 4_000_000);
        assert_eq!(
            gap_map.display(2_500_000),
            2_500_000,
            "Ordinary empty space must retain its width"
        );
        p.apply_edit(transition(1_000_000)).unwrap();
        p.apply_edit(EditOperation::SetTrackSpeed {
            track_id: "track-screen".into(),
            speed_milli: 2000,
        })
        .unwrap();
        let map = TimelineTimeMap::new(&p);
        assert_eq!(map.display_duration(), 1_500_000);
        assert_eq!(map.display(500_000), map.display(1_000_000));
        assert_eq!(map.percent(p.duration_ticks), 100.0);
    }
}
