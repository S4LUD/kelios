use super::*;

/// Draw source samples in the same presentation clock as clip edges, ruler and
/// playhead. A continuous imported clip is not uniformly squeezed over a hold.
pub(super) fn mapped_waveform_path(
    waveform: &kelios_project::AudioWaveform,
    clip: &kelios_project::TimelineClip,
    map: &TimelineTimeMap,
    start: u64,
    duration: u64,
    ticks_per_second: u32,
) -> String {
    let (left, width) = map.span(start, duration);
    if width == 0 || duration == 0 {
        return String::new();
    }
    if width == duration {
        return waveform_svg_path(waveform, clip, ticks_per_second);
    }
    let mut path = String::new();
    for (from, to) in map.visible_spans(start, duration) {
        let mut portion = clip.clone();
        let source_offset = |tick: u64| {
            ((u128::from(tick - start) * u128::from(clip.source_duration_ticks()))
                / u128::from(duration)) as u64
        };
        let source_start = source_offset(from);
        let source_end = source_offset(to);
        if source_end <= source_start {
            continue;
        }
        portion.source_start_ticks = clip.source_start_ticks.saturating_add(source_start);
        portion.source_duration_ticks = Some(source_end - source_start);
        portion.duration_ticks = to - from;
        let x = |tick| map.display(tick).saturating_sub(left) as f32 * 1000.0 / width as f32;
        // Share the existing 900-point drawing density across portions, rather
        // than multiplying work by 900 for every transition in a long song.
        let points = (900.0 * f64::from(x(to) - x(from)) / 1000.0).ceil() as usize;
        path.push_str(&waveform_svg_path_bounded(
            waveform,
            &portion,
            ticks_per_second,
            (x(from), x(to)),
            points,
        ));
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (
        ProjectManifest,
        kelios_project::TimelineClip,
        kelios_project::AudioWaveform,
    ) {
        let mut project = ProjectManifest::new("waveform-clock", 10.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        let clip = project.tracks[0].clips[0].clone();
        project
            .apply_edit(EditOperation::Split {
                clip_id: clip.id.clone(),
                timeline_ticks: 4_000_000,
            })
            .unwrap();
        project
            .apply_edit(EditOperation::SetTransition {
                clip_id: clip.id.clone(),
                transition: Some(kelios_project::ClipTransition {
                    kind: kelios_project::TransitionKind::Fade,
                    duration_ticks: 1_000_000,
                    inserted: true,
                    speed_base_duration_ticks: None,
                }),
            })
            .unwrap();
        let peaks = (0..100)
            .map(|index| kelios_project::WaveformPeak(-index * 100, index * 100))
            .collect();
        (
            project,
            clip,
            kelios_project::AudioWaveform {
                points_per_second: 10,
                peaks,
            },
        )
    }

    #[test]
    fn waveform_uses_two_correctly_anchored_paths_not_one_squeezed_shape() {
        let (project, clip, waveform) = fixture();
        let before = project.clone();
        let map = TimelineTimeMap::new(&project);
        let path = mapped_waveform_path(&waveform, &clip, &map, 0, 10_000_000, 1_000_000);
        assert_eq!(
            map.visible_spans(0, 10_000_000),
            vec![(0, 4_000_000), (5_000_000, 10_000_000)]
        );
        assert_eq!(path.matches('M').count(), 2);
        assert!(
            path.contains("ZM444.44,"),
            "The incoming waveform starts at the collapsed cut, not halfway across the squeezed SVG: {path}"
        );
        // Each portion is independently source-trimmed; the hidden second is
        // skipped in the drawing, not removed from audio or stretched elsewhere.
        let mut first = clip.clone();
        first.duration_ticks = 4_000_000;
        first.source_duration_ticks = Some(4_000_000);
        let mut second = clip.clone();
        second.source_start_ticks = 5_000_000;
        second.duration_ticks = 5_000_000;
        second.source_duration_ticks = Some(5_000_000);
        assert_eq!(
            path,
            format!(
                "{}{}",
                waveform_svg_path_between(&waveform, &first, 1_000_000, 0.0, 4000.0 / 9.0),
                waveform_svg_path_between(&waveform, &second, 1_000_000, 4000.0 / 9.0, 1000.0)
            )
        );
        assert_eq!(project, before);
    }

    #[test]
    fn ordinary_spans_match_existing_drawing_and_hidden_spans_have_no_fake_width() {
        let (project, clip, waveform) = fixture();
        let map = TimelineTimeMap::new(&project);
        assert_eq!(
            mapped_waveform_path(&waveform, &clip, &map, 5_000_000, 2_000_000, 1_000_000),
            waveform_svg_path(&waveform, &clip, 1_000_000)
        );
        assert!(
            mapped_waveform_path(&waveform, &clip, &map, 4_200_000, 500_000, 1_000_000).is_empty()
        );
        assert_eq!(
            map.visible_spans(3_000_000, 1_500_000),
            vec![(3_000_000, 4_000_000)]
        );
        assert_eq!(
            map.visible_spans(4_500_000, 1_000_000),
            vec![(5_000_000, 5_500_000)]
        );
    }

    #[test]
    fn retimed_trimmed_audio_and_drag_preview_use_source_ratio_and_preview_position() {
        let (project, mut clip, waveform) = fixture();
        let map = TimelineTimeMap::new(&project);
        clip.source_start_ticks = 1_000_000;
        clip.source_duration_ticks = Some(6_000_000);
        clip.duration_ticks = 3_000_000;
        let path = mapped_waveform_path(&waveform, &clip, &map, 3_000_000, 3_000_000, 1_000_000);
        let mut first = clip.clone();
        first.source_duration_ticks = Some(2_000_000);
        first.duration_ticks = 1_000_000;
        let mut second = first.clone();
        second.source_start_ticks = 5_000_000;
        assert_eq!(
            path,
            format!(
                "{}{}",
                waveform_svg_path_between(&waveform, &first, 1_000_000, 0.0, 500.0),
                waveform_svg_path_between(&waveform, &second, 1_000_000, 500.0, 1000.0)
            )
        );
    }

    #[test]
    fn hidden_samples_are_not_smeared_into_visible_audio_and_multiple_holds_stay_bounded() {
        let (mut project, clip, mut waveform) = fixture();
        for (index, peak) in waveform.peaks.iter_mut().enumerate() {
            *peak = if (40..50).contains(&index) {
                kelios_project::WaveformPeak(-32767, 32767)
            } else {
                kelios_project::WaveformPeak(0, 0)
            };
        }
        let path = mapped_waveform_path(
            &waveform,
            &clip,
            &TimelineTimeMap::new(&project),
            0,
            10_000_000,
            1_000_000,
        );
        assert!(
            !path.contains(",4.00"),
            "Hidden peaks must not be squeezed into visible waveform positions"
        );
        let next = project.tracks[0].clips[1].id.clone();
        project
            .apply_edit(EditOperation::Split {
                clip_id: next.clone(),
                timeline_ticks: 8_000_000,
            })
            .unwrap();
        project
            .apply_edit(EditOperation::SetTransition {
                clip_id: next,
                transition: Some(kelios_project::ClipTransition {
                    kind: kelios_project::TransitionKind::Fade,
                    duration_ticks: 800_000,
                    inserted: true,
                    speed_base_duration_ticks: None,
                }),
            })
            .unwrap();
        waveform.points_per_second = 10_000;
        waveform.peaks = vec![kelios_project::WaveformPeak(-1000, 1000); 100_000];
        let path = mapped_waveform_path(
            &waveform,
            &clip,
            &TimelineTimeMap::new(&project),
            0,
            10_000_000,
            1_000_000,
        );
        assert_eq!(path.matches('M').count(), 3);
        assert!(
            path.matches('L').count() < 1900,
            "Drawing density is shared across all visible portions"
        );
    }
}
