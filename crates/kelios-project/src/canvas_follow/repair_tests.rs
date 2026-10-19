use super::*;

fn event(at: u64, x: u16, y: u16) -> InteractionEvent {
    InteractionEvent {
        at_ticks: at,
        kind: InteractionKind::CaretActivity,
        x,
        y,
        cursor: CursorAppearance::IBeam,
    }
}

fn corrupted() -> ProjectManifest {
    let mut project = ProjectManifest::new("caret-anchor", 4.0, 75);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.add_recording_track(TrackKind::Audio, "imported.wav");
    project.output_canvas.aspect = OutputAspect::Portrait;
    project.output_canvas.framing.fit = CanvasFit::Fill;
    // The reported stationary anchor interrupted by single-frame real points.
    project.interactions = (0..150)
        .map(|index| event(index * 20_000, 6040, 8526))
        .collect();
    for (time, x, y) in [
        (800_000, 7322, 8040),
        (1_200_000, 9078, 8040),
        (1_600_000, 9390, 8040),
    ] {
        let sample = project
            .interactions
            .iter_mut()
            .find(|event| event.at_ticks == time)
            .unwrap();
        *sample = event(time, x, y);
    }
    project
}

fn follow(project: &mut ProjectManifest, mode: CanvasFollowMode) {
    project
        .apply_edit(EditOperation::SetCanvasFollow {
            settings: Some(CanvasFollowSettings {
                mode,
                source_aspect_milli: 1778,
            }),
        })
        .unwrap();
}

#[test]
fn repeated_anchor_returns_do_not_pull_the_crop_back_on_the_next_frame() {
    for mode in [CanvasFollowMode::Typing, CanvasFollowMode::Smart] {
        let mut project = corrupted();
        let before = project.clone();
        follow(&mut project, mode);
        let plan = project.canvas_follow.as_ref().unwrap();
        assert_eq!(plan.version, 7);
        assert!(
            plan.points
                .iter()
                .filter(|point| point.at_ticks >= 800_000)
                .all(|point| point.target.unwrap()[0] != 6040)
        );
        let mut previous = plan.position_at(800_000).0;
        for frame in 1..=500 {
            let current = plan.position_at(800_000 + frame * 4_167).0;
            assert!(
                current >= previous,
                "Camera must not reverse between usable caret updates"
            );
            previous = current;
        }
        assert!(previous > 8300.0);
        assert_eq!(project.interactions, before.interactions);
        assert_eq!(project.tracks, before.tracks);
        assert_eq!(project.duration_ticks, before.duration_ticks);
    }
}

#[test]
fn genuine_wraps_reversals_clicks_and_non_corrupt_metadata_keep_their_positions() {
    let mut project = corrupted();
    // A real wrap and direction change away from the bad anchor stay intact.
    project
        .interactions
        .iter_mut()
        .find(|event| event.at_ticks == 2_000_000)
        .unwrap()
        .clone_from(&event(2_000_000, 6500, 8262));
    follow(&mut project, CanvasFollowMode::Typing);
    let plan = project.canvas_follow.as_ref().unwrap();
    assert!(
        plan.points
            .iter()
            .any(|point| point.at_ticks == 2_000_000 && point.target.unwrap()[0] == 6500)
    );
    assert!(plan.position_at(2_100_000).0 < plan.position_at(2_000_000).0);
    // An explicit click ends the repair episode; returning there is legitimate.
    project.interactions.push(event(3_000_000, 9600, 8262));
    project.interactions.push(InteractionEvent {
        kind: InteractionKind::Click,
        ..event(3_100_000, 6040, 8526)
    });
    project.interactions.push(event(3_120_000, 6040, 8526));
    follow(&mut project, CanvasFollowMode::Typing);
    assert_eq!(
        project
            .canvas_follow
            .as_ref()
            .unwrap()
            .points
            .last()
            .unwrap()
            .target
            .unwrap()[0],
        6040
    );
}

#[test]
fn isolated_spikes_and_same_line_navigation_are_not_classified_as_bad_anchors() {
    for keep_points in [1, 2, 3] {
        let mut project = corrupted();
        let mut seen = 0;
        for sample in &mut project.interactions {
            if sample.x != 6040 {
                seen += 1;
                if seen > keep_points {
                    *sample = event(sample.at_ticks, 6040, 8526);
                } else if keep_points == 3 {
                    sample.y = 8526;
                }
            }
        }
        follow(&mut project, CanvasFollowMode::Typing);
        assert!(
            project
                .canvas_follow
                .as_ref()
                .unwrap()
                .points
                .iter()
                .any(|point| point.at_ticks > 800_000 && point.target.unwrap()[0] == 6040)
        );
    }
}

#[test]
fn old_saved_plan_is_repaired_on_decode_without_rewriting_the_source_metadata() {
    let mut project = corrupted();
    follow(&mut project, CanvasFollowMode::Typing);
    let expected = project.canvas_follow.clone();
    let mut value = serde_json::to_value(&project).unwrap();
    value["canvas_follow"]["version"] = 4.into();
    value["canvas_follow"]
        .as_object_mut()
        .unwrap()
        .remove("caret_ramp_starts");
    let loaded = decode_manifest(&serde_json::to_vec(&value).unwrap(), "anchor-repair").unwrap();
    assert_eq!(loaded.canvas_follow, expected);
    assert_eq!(loaded.interactions, project.interactions);
    assert_eq!(loaded.tracks, project.tracks);
}

#[test]
fn speed_and_seeking_use_the_same_repaired_source_trajectory() {
    let mut project = corrupted();
    follow(&mut project, CanvasFollowMode::Smart);
    let original = project.clone();
    for speed in [1000, 3000] {
        project
            .apply_edit(EditOperation::SetTrackSpeed {
                track_id: "track-screen".into(),
                speed_milli: speed,
            })
            .unwrap();
        assert_eq!(project.canvas_follow, original.canvas_follow);
        for source in [820_000, 1_240_000, 2_000_000, 900_000, 2_000_000] {
            let actual = project
                .canvas_follow_position_at(source * 1000 / u64::from(speed))
                .unwrap();
            let expected = original.canvas_follow_position_at(source).unwrap();
            assert!((actual.0 - expected.0).abs() < 0.0003);
        }
    }
}

#[test]
fn ignored_anchor_samples_keep_smart_typing_priority_until_activity_expires() {
    let mut project = corrupted();
    project.interactions.push(InteractionEvent {
        kind: InteractionKind::CursorMove,
        ..event(1_900_000, 1500, 5000)
    });
    project.interactions.sort_by_key(|event| event.at_ticks);
    follow(&mut project, CanvasFollowMode::Smart);
    let plan = project.canvas_follow.as_ref().unwrap();
    assert!(
        plan.position_at(2_900_000).0 > 8300.0,
        "Ongoing typing with rejected anchor geometry must not hand control to the parked mouse"
    );
    assert!(
        plan.points
            .iter()
            .filter(|point| point.at_ticks >= 1_600_000 && point.at_ticks < 3_780_000)
            .all(|point| point.target.unwrap()[0] > 8300)
    );
    assert!(
        plan.points
            .iter()
            .any(|point| point.at_ticks >= 3_780_000 && point.target.unwrap()[0] < 2000),
        "Normal mouse following must resume once typing activity actually expires"
    );
}
