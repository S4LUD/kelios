use super::*;

/// Collapse held intervals consistently on video and every aligned media lane.
/// Only display bounds change; playback, edits, audio and export keep real times.
pub(super) fn clip_visual_bounds(
    time_map: &TimelineTimeMap,
    _clip: &kelios_project::TimelineClip,
    displayed_start: u64,
    displayed_duration: u64,
) -> (u64, u64) {
    time_map.span(displayed_start, displayed_duration)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adjoining_cards_meet_at_marker_without_changing_timing() {
        let mut p = ProjectManifest::new("joined-cards", 2.0, 30);
        p.add_recording_track(TrackKind::Screen, "screen.mp4");
        p.add_recording_track(TrackKind::Microphone, "microphone.wav");
        p.apply_edit(EditOperation::Split {
            clip_id: "clip-screen".into(),
            timeline_ticks: 1_000_000,
        })
        .unwrap();
        p.apply_edit(EditOperation::SetTransition {
            clip_id: "clip-screen".into(),
            transition: Some(kelios_project::ClipTransition {
                speed_base_duration_ticks: None,
                kind: kelios_project::TransitionKind::Fade,
                duration_ticks: 1_000_000,
                inserted: true,
            }),
        })
        .unwrap();
        let before = p.clone();
        let track = &p.tracks[0];
        let bounds = track
            .clips
            .iter()
            .map(|clip| {
                clip_visual_bounds(
                    &TimelineTimeMap::new(&p),
                    clip,
                    clip.timeline_start_ticks,
                    clip.duration_ticks,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(bounds, vec![(0, 1_000_000), (1_000_000, 1_000_000)]);
        assert_eq!(
            bounds[0].0 + bounds[0].1,
            bounds[1].0,
            "Only two clip cards, with no spacer"
        );
        assert_eq!(p, before);
        assert_eq!(p.duration_ticks, 3_000_000);
        assert_eq!(track.clips[1].timeline_start_ticks, 2_000_000);
        let audio = &p.tracks[1];
        let audio_bounds = audio
            .clips
            .iter()
            .map(|clip| {
                clip_visual_bounds(
                    &TimelineTimeMap::new(&p),
                    clip,
                    clip.timeline_start_ticks,
                    clip.duration_ticks,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            audio_bounds, bounds,
            "Audio and video must meet at the same visual seam"
        );
    }
    #[test]
    fn ordinary_cards_keep_their_original_bounds() {
        let mut p = ProjectManifest::new("bounds", 2.0, 30);
        p.add_recording_track(TrackKind::Screen, "screen.mp4");
        let track = &p.tracks[0];
        let clip = &track.clips[0];
        assert_eq!(
            clip_visual_bounds(&TimelineTimeMap::new(&p), clip, 200_000, 500_000),
            (200_000, 500_000)
        );
    }
    #[test]
    fn middle_card_joins_both_neighbors() {
        let mut p = ProjectManifest::new("three-cards", 3.0, 30);
        p.add_recording_track(TrackKind::Screen, "screen.mp4");
        p.apply_edit(EditOperation::Split {
            clip_id: "clip-screen".into(),
            timeline_ticks: 1_000_000,
        })
        .unwrap();
        let right = p.tracks[0].clips[1].id.clone();
        p.apply_edit(EditOperation::Split {
            clip_id: right,
            timeline_ticks: 2_000_000,
        })
        .unwrap();
        p.apply_edit(EditOperation::SetTransitions {
            scope: kelios_project::TransitionEditScope::AllCuts {
                track_id: "track-screen".into(),
            },
            transition: Some(kelios_project::ClipTransition {
                speed_base_duration_ticks: None,
                kind: kelios_project::TransitionKind::Fade,
                duration_ticks: 1_000_000,
                inserted: true,
            }),
        })
        .unwrap();
        let track = &p.tracks[0];
        let bounds = track
            .clips
            .iter()
            .map(|clip| {
                clip_visual_bounds(
                    &TimelineTimeMap::new(&p),
                    clip,
                    clip.timeline_start_ticks,
                    clip.duration_ticks,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            bounds,
            vec![
                (0, 1_000_000),
                (1_000_000, 1_000_000),
                (2_000_000, 1_000_000)
            ]
        );
        assert!(
            bounds
                .windows(2)
                .all(|pair| pair[0].0 + pair[0].1 == pair[1].0)
        );
    }
}
