use super::*;

fn event(at_ticks: u64, x: u16, y: u16) -> InteractionEvent {
    InteractionEvent {
        at_ticks,
        kind: InteractionKind::CaretActivity,
        x,
        y,
        cursor: CursorAppearance::IBeam,
    }
}

// Geometry/timing pattern from the reported recording; no media or typed text.
fn reported() -> ProjectManifest {
    let mut p = ProjectManifest::new("early-caret", 34.0, 75);
    p.add_recording_track(TrackKind::Screen, "screen.mp4");
    p.add_recording_track(TrackKind::Audio, "imported.wav");
    p.output_canvas.aspect = OutputAspect::Portrait;
    p.output_canvas.framing.fit = CanvasFit::Fill;
    p.interactions = (0..550)
        .map(|i| event(13_107_000 + i * 20_000, 6389, 8526))
        .collect();
    for (at, x, y) in [
        (13_538_000, 6514, 8040),
        (13_756_000, 6722, 8040),
        (14_144_000, 7134, 8040),
        (14_578_000, 7582, 8040),
        (14_857_000, 7890, 8040),
        (15_230_000, 8270, 8040),
        (15_383_000, 8442, 8040),
        (16_374_000, 9479, 8040),
        (16_712_000, 9823, 8040),
        (17_563_000, 7269, 8225),
        (18_059_000, 7791, 8225),
        (19_328_000, 9098, 8225),
    ] {
        p.interactions.push(event(at, x, y));
    }
    p.interactions.sort_by_key(|e| e.at_ticks);
    p
}

fn enable(p: &mut ProjectManifest, mode: CanvasFollowMode) {
    p.apply_edit(EditOperation::SetCanvasFollow {
        settings: Some(CanvasFollowSettings {
            mode,
            source_aspect_milli: 1778,
        }),
    })
    .unwrap();
}

#[test]
fn early_first_caret_does_not_disable_repair_or_continuous_motion() {
    for mode in [CanvasFollowMode::Typing, CanvasFollowMode::Smart] {
        let mut p = reported();
        let original = p.clone();
        enable(&mut p, mode);
        let plan = p.canvas_follow.as_ref().unwrap();
        assert!(
            plan.points
                .iter()
                .filter(|p| p.at_ticks >= 13_538_000)
                .all(|p| p.target.unwrap()[0] != 6389),
            "Never return to the stale anchor"
        );
        // The normal dead zone ends at 14.578 s; do not force earlier motion.
        assert!(plan.caret_ramp_starts.contains(&14_578_000));
        assert!(
            plan.position_at(14_830_000).0 > plan.position_at(14_730_000).0,
            "Keep moving near the end of the sparse caret interval"
        );
        let mut previous = plan.position_at(13_538_000).0;
        for at in (13_538_000..17_563_000).step_by(4_167) {
            let current = plan.position_at(at).0;
            assert!(current >= previous, "No repeated backward pull at {at}");
            previous = current;
        }
        assert!(
            !plan.caret_ramp_starts.contains(&16_712_000),
            "Do not interpolate a wrap"
        );
        assert!(plan.position_at(17_700_000).0 < plan.position_at(17_563_000).0);
        assert_eq!(p.interactions, original.interactions);
        assert_eq!(p.tracks, original.tracks);
        assert_eq!(p.duration_ticks, original.duration_ticks);
    }
}

#[test]
fn repair_is_independent_of_the_first_usable_sample_startup_delay() {
    for delay in [20_000, 100_000, 431_000, 499_000, 500_000, 800_000] {
        let mut p = reported();
        let first = p
            .interactions
            .iter_mut()
            .find(|e| e.at_ticks == 13_538_000)
            .unwrap();
        first.at_ticks = 13_107_000 + delay;
        p.interactions.sort_by_key(|e| e.at_ticks);
        enable(&mut p, CanvasFollowMode::Typing);
        assert!(
            p.canvas_follow
                .as_ref()
                .unwrap()
                .points
                .iter()
                .filter(|e| e.at_ticks >= 14_144_000)
                .all(|e| e.target.unwrap()[0] != 6389),
            "Startup delay {delay} must not disable repair"
        );
    }
}

#[test]
fn caret_repair_does_not_change_mouse_only_following() {
    let mut with = reported();
    for (at, x) in [
        (0, 5000),
        (1_000_000, 8000),
        (14_000_000, 2000),
        (15_000_000, 7000),
    ] {
        with.interactions.push(InteractionEvent {
            kind: InteractionKind::CursorMove,
            ..event(at, x, 5000)
        });
    }
    with.interactions.sort_by_key(|e| e.at_ticks);
    let mut without = with.clone();
    without
        .interactions
        .retain(|e| e.kind != InteractionKind::CaretActivity);
    enable(&mut with, CanvasFollowMode::Mouse);
    enable(&mut without, CanvasFollowMode::Mouse);
    assert_eq!(with.canvas_follow, without.canvas_follow);
}

#[test]
fn saved_v6_plans_upgrade_without_mutating_events_or_tracks() {
    let mut p = reported();
    enable(&mut p, CanvasFollowMode::Smart);
    let expected = p.canvas_follow.clone();
    p.canvas_follow.as_mut().unwrap().version = 6;
    let loaded = decode_manifest(&serde_json::to_vec(&p).unwrap(), "early-caret").unwrap();
    assert_eq!(loaded.canvas_follow, expected);
    assert_eq!(loaded.interactions, p.interactions);
    assert_eq!(loaded.tracks, p.tracks);
    assert_eq!(loaded.duration_ticks, p.duration_ticks);
}
