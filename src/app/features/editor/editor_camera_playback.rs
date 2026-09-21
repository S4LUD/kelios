use super::*;

pub(super) fn layout_ranges(project: &ProjectManifest) -> Vec<(f64, f64)> {
    let ticks_per_second = f64::from(project.timebase.ticks_per_second.max(1));
    project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Camera)
        .map(|track| {
            track
                .clips
                .iter()
                .map(|clip| {
                    (
                        clip.timeline_start_ticks as f64 / ticks_per_second,
                        clip.timeline_start_ticks
                            .saturating_add(clip.duration_ticks) as f64
                            / ticks_per_second,
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn active_layout(ranges: &[(f64, f64)], timeline_seconds: f64) -> usize {
    ranges
        .iter()
        .position(|(start, end)| timeline_seconds >= *start && timeline_seconds < *end)
        .unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::active_layout;

    #[test]
    fn camera_layout_switches_at_the_exact_segment_boundary() {
        let ranges = [(0.0, 2.5), (2.5, 4.0), (4.0, 7.0)];

        assert_eq!(active_layout(&ranges, 2.499), 0);
        assert_eq!(active_layout(&ranges, 2.5), 1);
        assert_eq!(active_layout(&ranges, 4.0), 2);
        assert_eq!(active_layout(&ranges, 7.0), usize::MAX);
    }
}
