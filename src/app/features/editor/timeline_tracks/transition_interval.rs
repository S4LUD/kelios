use super::*;

/// Display an inserted interval as adjoining halves on every aligned media lane.
/// Only display bounds change; playback, edits, audio and export keep real times.
pub(super) fn clip_visual_bounds(
    project: &ProjectManifest,
    clip: &kelios_project::TimelineClip,
    displayed_start: u64,
    displayed_duration: u64,
) -> (u64, u64) {
    let mut outgoing = 0;
    let mut incoming = 0;
    let clip_end = clip
        .timeline_start_ticks
        .saturating_add(clip.duration_ticks);
    for screen in project
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Screen)
        .flat_map(|track| &track.clips)
    {
        let Some(effect) = screen.transition_out.filter(|effect| effect.inserted) else {
            continue;
        };
        let at = screen
            .timeline_start_ticks
            .saturating_add(screen.duration_ticks);
        if clip_end == at {
            outgoing = effect.duration_ticks / 2;
        }
        if clip.timeline_start_ticks == at.saturating_add(effect.duration_ticks) {
            incoming = effect.duration_ticks - effect.duration_ticks / 2;
        }
    }
    let start = displayed_start.saturating_sub(incoming);
    (
        start,
        displayed_duration
            .saturating_add(outgoing)
            .saturating_add(displayed_start - start),
    )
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
            transition: Some(kelios_project::ClipTransition { speed_base_duration_ticks: None,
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
                clip_visual_bounds(&p, clip, clip.timeline_start_ticks, clip.duration_ticks)
            })
            .collect::<Vec<_>>();
        assert_eq!(bounds, vec![(0, 1_500_000), (1_500_000, 1_500_000)]);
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
                clip_visual_bounds(&p, clip, clip.timeline_start_ticks, clip.duration_ticks)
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
            clip_visual_bounds(&p, clip, 200_000, 500_000),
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
            transition: Some(kelios_project::ClipTransition { speed_base_duration_ticks: None,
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
                clip_visual_bounds(&p, clip, clip.timeline_start_ticks, clip.duration_ticks)
            })
            .collect::<Vec<_>>();
        assert_eq!(
            bounds,
            vec![
                (0, 1_500_000),
                (1_500_000, 2_000_000),
                (3_500_000, 1_500_000)
            ]
        );
        assert!(bounds
            .windows(2)
            .all(|pair| pair[0].0 + pair[0].1 == pair[1].0));
    }
}
