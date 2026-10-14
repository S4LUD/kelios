use super::*;

pub(super) fn layout_ranges(project: &ProjectManifest) -> Vec<(f64, f64)> {
    let ticks_per_second = f64::from(project.timebase.ticks_per_second.max(1));
    project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Camera && !track.muted)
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
    fn hidden_camera_has_no_preview_layout_ranges() {
        let mut project=kelios_project::ProjectManifest::new("camera",1.0,30);
        project.add_recording_track(kelios_project::TrackKind::Camera,"camera.mp4");
        assert_eq!(super::layout_ranges(&project),vec![(0.0,1.0)]);
        project.tracks.iter_mut().find(|track|track.kind==kelios_project::TrackKind::Camera).unwrap().muted=true;
        assert!(super::layout_ranges(&project).is_empty());
    }

    #[test]
    fn camera_layout_switches_at_the_exact_segment_boundary() {
        let ranges = [(0.0, 2.5), (2.5, 4.0), (4.0, 7.0)];

        assert_eq!(active_layout(&ranges, 2.499), 0);
        assert_eq!(active_layout(&ranges, 2.5), 1);
        assert_eq!(active_layout(&ranges, 4.0), 2);
        assert_eq!(active_layout(&ranges, 7.0), usize::MAX);
    }
}
