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

fn fixture() -> ProjectManifest {
    let mut project = ProjectManifest::new("sparse-caret", 6.0, 75);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.add_recording_track(TrackKind::Audio, "imported.wav");
    project.output_canvas.aspect = OutputAspect::Portrait;
    project.output_canvas.framing.fit = CanvasFit::Fill;
    project.interactions = (0..300)
        .map(|index| event(index * 20_000, 6040, 8526))
        .collect();
    for (at, x) in [
        (800_000, 7200),
        (2_000_000, 7800),
        (3_200_000, 8400),
        (4_400_000, 8000),
        (5_200_000, 7600),
    ] {
        *project
            .interactions
            .iter_mut()
            .find(|event| event.at_ticks == at)
            .unwrap() = event(at, x, 8040);
    }
    project
}

fn enable(project: &mut ProjectManifest, mode: CanvasFollowMode) {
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
fn sparse_repaired_typing_keeps_moving_late_in_the_gap_without_frame_sampling() {
    for mode in [CanvasFollowMode::Typing, CanvasFollowMode::Smart] {
        let mut project = fixture();
        let before = project.clone();
        enable(&mut project, mode);
        let plan = project.canvas_follow.as_ref().unwrap();
        assert_eq!(plan.version, 7);
        assert!(plan.caret_ramp_starts.contains(&800_000));
        assert!(plan.caret_ramp_starts.contains(&2_000_000));
        assert!(
            !plan.caret_ramp_starts.contains(&3_200_000),
            "Never anticipate the later direction reversal"
        );
        let mut previous = plan.position_at(1_800_000).0;
        for frame in 1..=47 {
            let current = plan.position_at(1_800_000 + frame * 4_167).0;
            assert!(
                current > previous,
                "Every 240 Hz frame must keep moving through the repaired gap"
            );
            previous = current;
        }
        let before_boundary = plan.position_at(1_980_000).0;
        let at_boundary = plan.position_at(2_000_000).0;
        let after_boundary = plan.position_at(2_020_000).0;
        assert!(
            at_boundary - before_boundary >= 8.0,
            "Do not settle into a stop before the next sample"
        );
        assert!(
            ((after_boundary - at_boundary) - (at_boundary - before_boundary)).abs() <= 2.0,
            "A new ramp must not restart the camera's velocity"
        );
        assert!(
            plan.points.len() < 15,
            "Use analytic segments, not per-frame keyframes"
        );
        assert_eq!(project.interactions, before.interactions);
        assert_eq!(project.tracks, before.tracks);
        assert_eq!(project.duration_ticks, before.duration_ticks);
    }
}

#[test]
fn wraps_clicks_idle_and_unrepaired_input_are_not_blended() {
    let mut wrapped = fixture();
    for event in &mut wrapped.interactions {
        if event.x != 6040 && event.at_ticks >= 4_400_000 {
            event.y = 8262;
        }
    }
    enable(&mut wrapped, CanvasFollowMode::Typing);
    assert!(
        !wrapped
            .canvas_follow
            .as_ref()
            .unwrap()
            .caret_ramp_starts
            .contains(&3_200_000)
    );
    let mut clicked = fixture();
    clicked.interactions.push(InteractionEvent {
        kind: InteractionKind::Click,
        ..event(1_400_000, 7000, 8040)
    });
    clicked.interactions.sort_by_key(|event| event.at_ticks);
    enable(&mut clicked, CanvasFollowMode::Typing);
    assert!(
        !clicked
            .canvas_follow
            .as_ref()
            .unwrap()
            .caret_ramp_starts
            .contains(&800_000)
    );
    let mut idle = fixture();
    idle.interactions
        .retain(|event| event.at_ticks <= 1_020_000 || event.at_ticks >= 1_900_000);
    enable(&mut idle, CanvasFollowMode::Typing);
    assert!(
        !idle
            .canvas_follow
            .as_ref()
            .unwrap()
            .caret_ramp_starts
            .contains(&800_000)
    );
    let mut clean = fixture();
    clean.interactions = (0..300)
        .map(|index| event(index * 20_000, 6500 + index as u16 * 10, 8040))
        .collect();
    enable(&mut clean, CanvasFollowMode::Typing);
    assert!(
        clean
            .canvas_follow
            .as_ref()
            .unwrap()
            .caret_ramp_starts
            .is_empty()
    );
    let mut mouse = fixture();
    mouse.interactions.push(InteractionEvent {
        kind: InteractionKind::CursorMove,
        ..event(0, 5000, 5000)
    });
    mouse.interactions.sort_by_key(|event| event.at_ticks);
    enable(&mut mouse, CanvasFollowMode::Mouse);
    assert!(
        mouse
            .canvas_follow
            .as_ref()
            .unwrap()
            .caret_ramp_starts
            .is_empty()
    );
}

#[test]
fn ramp_boundaries_are_continuous_without_overshoot_and_stop_after_the_last_sample() {
    let mut project = fixture();
    enable(&mut project, CanvasFollowMode::Typing);
    let plan = project.canvas_follow.as_ref().unwrap();
    for point in &plan.points {
        let left = plan.position_at(point.at_ticks.saturating_sub(1));
        let right = plan.position_at(point.at_ticks);
        assert!((left.0 - right.0).abs() <= 1.0 && (left.1 - right.1).abs() <= 1.0);
    }
    let turn = plan.position_at(4_400_000).0;
    assert!(
        plan.position_at(4_300_000).0 <= turn,
        "No premature motion toward the reversed target"
    );
    assert!(plan.position_at(4_410_000).0 < turn);
    for at in (0..6_000_000).step_by(4_167) {
        let p = plan.position_at(at);
        assert!((0.0..=10_000.0).contains(&p.0) && (0.0..=10_000.0).contains(&p.1));
    }
    assert!(
        (plan.position_at(20_000_000).0 - 7600.0).abs() <= 1.0,
        "Never extrapolate beyond the last target"
    );
}

#[test]
fn malformed_ramp_references_and_legacy_plans_are_validated_and_upgraded_safely() {
    let mut project = fixture();
    enable(&mut project, CanvasFollowMode::Typing);
    assert!(
        !project
            .canvas_follow
            .as_ref()
            .unwrap()
            .caret_ramp_starts
            .is_empty()
    );
    let bytes = serde_json::to_vec(&project).unwrap();
    assert_eq!(decode_manifest(&bytes, "ramps").unwrap(), project);
    for bad in [
        vec![1],
        vec![800_000, 800_000],
        vec![2_000_000, 800_000],
        vec![
            project
                .canvas_follow
                .as_ref()
                .unwrap()
                .points
                .last()
                .unwrap()
                .at_ticks,
        ],
    ] {
        let mut invalid = project.clone();
        invalid.canvas_follow.as_mut().unwrap().caret_ramp_starts = bad;
        assert!(invalid.validate().is_err());
    }
    let mut discontinuous = project.clone();
    let plan = discontinuous.canvas_follow.as_mut().unwrap();
    let start = plan.caret_ramp_starts[0];
    let index = plan
        .points
        .binary_search_by_key(&start, |point| point.at_ticks)
        .unwrap();
    plan.points[index + 1].x += 100;
    assert!(
        discontinuous.validate().is_err(),
        "Reject a ramp whose saved boundary would jump"
    );
    let mut old = serde_json::to_value(&project).unwrap();
    old["canvas_follow"]["version"] = 5.into();
    old["canvas_follow"]
        .as_object_mut()
        .unwrap()
        .remove("caret_ramp_starts");
    let loaded = decode_manifest(&serde_json::to_vec(&old).unwrap(), "v5").unwrap();
    assert_eq!(loaded.canvas_follow, project.canvas_follow);
    assert_eq!(loaded.interactions, project.interactions);
    assert_eq!(loaded.tracks, project.tracks);
}

#[test]
fn interpolated_motion_uses_the_source_clock_at_one_and_three_x_and_on_replay() {
    let mut project = fixture();
    enable(&mut project, CanvasFollowMode::Smart);
    let source = project.clone();
    for speed in [1000, 3000] {
        project
            .apply_edit(EditOperation::SetTrackSpeed {
                track_id: "track-screen".into(),
                speed_milli: speed,
            })
            .unwrap();
        assert_eq!(project.canvas_follow, source.canvas_follow);
        for at in [1_000_000, 1_900_000, 2_010_000, 5_000_000, 1_900_000] {
            let actual = project
                .canvas_follow_position_at(at * 1000 / u64::from(speed))
                .unwrap();
            let expected = source.canvas_follow_position_at(at).unwrap();
            assert!((actual.0 - expected.0).abs() < 0.0003);
        }
    }
}
