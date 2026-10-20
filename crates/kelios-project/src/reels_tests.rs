use super::*;

fn fixture() -> ProjectManifest {
    let mut p = ProjectManifest::new("reels", 4.0, 30);
    p.add_recording_track(TrackKind::Screen, "screen.mp4");
    p.add_recording_track(TrackKind::Camera, "camera.mp4");
    p.add_recording_track(TrackKind::Audio, "audio.wav");
    let track = p
        .tracks
        .iter_mut()
        .find(|t| t.kind == TrackKind::Camera)
        .unwrap();
    track.clips[0].timeline_start_ticks = 1_000_000;
    track.clips[0].duration_ticks = 1_000_000;
    p
}

#[test]
fn opt_in_layout_preserves_all_source_edits_and_saved_standard_settings() {
    let mut p = fixture();
    p.output_canvas.padding_percent = 12;
    p.output_canvas.framing = CanvasFraming {
        fit: CanvasFit::Fit,
        x_percent: 20,
        y_percent: 80,
    };
    p.output_canvas.ambient.mode = CanvasBackgroundMode::BlurredVideo;
    let before = p.clone();
    for layout in [ReelsLayout::CameraTop, ReelsLayout::CameraBottom] {
        p.apply_edit(EditOperation::SetReelsLayout { layout })
            .unwrap();
        assert_eq!(p.output_canvas.aspect, OutputAspect::Portrait);
        let render = p.output_canvas.effective();
        assert_eq!(render.padding_percent, 0);
        assert_eq!(
            render.framing,
            CanvasFraming {
                fit: CanvasFit::Fill,
                ..Default::default()
            }
        );
        assert_eq!(render.ambient.mode, CanvasBackgroundMode::Color);
        assert_eq!(p.tracks, before.tracks);
        assert_eq!(p.interactions, before.interactions);
        assert_eq!(p.duration_ticks, before.duration_ticks);
        assert_eq!(p.assets, before.assets);
        assert_eq!(p.output_canvas.padding_percent, 12);
    }
    p.apply_edit(EditOperation::SetReelsLayout {
        layout: ReelsLayout::Standard,
    })
    .unwrap();
    let mut expected = before.output_canvas;
    expected.aspect = OutputAspect::Portrait;
    assert_eq!(p.output_canvas, expected);
}

#[test]
fn camera_regions_are_half_open_and_fall_back_when_hidden_or_absent() {
    let mut p = fixture();
    p.apply_edit(EditOperation::SetReelsLayout {
        layout: ReelsLayout::CameraTop,
    })
    .unwrap();
    for (ticks, active) in [
        (0, false),
        (999_999, false),
        (1_000_000, true),
        (1_999_999, true),
        (2_000_000, false),
        (3_000_000, false),
    ] {
        let camera = p.reels_camera_at(ticks).is_some();
        assert_eq!(camera, active);
        let regions = p.output_canvas.reels_regions(camera);
        assert_eq!(regions.main.height_milli, if active { 500 } else { 1000 });
        assert_eq!(regions.main.y_milli, if active { 500 } else { 0 });
        assert_eq!(regions.camera.is_some(), active);
    }
    p.output_canvas.reels = ReelsLayout::CameraBottom;
    assert_eq!(
        p.output_canvas.reels_regions(true).camera.unwrap().y_milli,
        500
    );
    let index = p
        .tracks
        .iter()
        .position(|t| t.kind == TrackKind::Camera)
        .unwrap();
    p.tracks[index].muted = true;
    assert!(p.reels_camera_at(1_500_000).is_none());
    p.tracks[index].muted = false;
    p.tracks[index].clips[0].visual.opacity_milli = 0;
    assert!(p.reels_camera_at(1_500_000).is_none());
    p.tracks.remove(index);
    assert!(p.reels_camera_at(1_500_000).is_none());
}

#[test]
fn portrait_only_and_legacy_roundtrip_do_not_change_existing_projects() {
    let p = fixture();
    let mut legacy = serde_json::to_value(&p).unwrap();
    legacy["schema_version"] = 27.into();
    legacy["output_canvas"]
        .as_object_mut()
        .unwrap()
        .remove("reels");
    assert_eq!(
        decode_manifest(&serde_json::to_vec(&legacy).unwrap(), "legacy").unwrap(),
        p
    );
    for aspect in [
        OutputAspect::Source,
        OutputAspect::Wide,
        OutputAspect::Square,
    ] {
        let mut canvas = OutputCanvas {
            aspect,
            reels: ReelsLayout::CameraTop,
            ..Default::default()
        };
        let original = canvas;
        canvas.reels = ReelsLayout::Standard;
        assert!(!original.reels_enabled());
        assert_eq!(
            original.placement((16.0, 9.0), (900.0, 1600.0)),
            canvas.placement((16.0, 9.0), (900.0, 1600.0))
        );
        assert_eq!(original.dimensions(320, 180), canvas.dimensions(320, 180));
    }
    let mut enabled = p;
    enabled
        .apply_edit(EditOperation::SetReelsLayout {
            layout: ReelsLayout::CameraBottom,
        })
        .unwrap();
    assert_eq!(
        decode_manifest(&serde_json::to_vec(&enabled).unwrap(), "reels").unwrap(),
        enabled
    );
    let mut bad = serde_json::to_value(&enabled).unwrap();
    bad["output_canvas"]["reels"] = "invalid".into();
    assert!(decode_manifest(&serde_json::to_vec(&bad).unwrap(), "bad").is_err());
}

#[test]
fn enabling_reels_suspends_follow_without_regenerating_or_losing_the_saved_plan() {
    let mut p = fixture();
    p.output_canvas.aspect = OutputAspect::Portrait;
    p.output_canvas.framing.fit = CanvasFit::Fill;
    p.interactions.push(InteractionEvent {
        at_ticks: 0,
        kind: InteractionKind::CursorMove,
        x: 8000,
        y: 5000,
        cursor: CursorAppearance::Arrow,
    });
    p.apply_edit(EditOperation::SetCanvasFollow {
        settings: Some(CanvasFollowSettings {
            mode: CanvasFollowMode::Smart,
            source_aspect_milli: 1778,
        }),
    })
    .unwrap();
    let saved = p.canvas_follow.clone();
    assert!(p.canvas_follow_active());
    p.apply_edit(EditOperation::SetReelsLayout {
        layout: ReelsLayout::CameraTop,
    })
    .unwrap();
    assert!(!p.canvas_follow_active());
    assert_eq!(p.canvas_follow, saved);
    p.apply_edit(EditOperation::SetReelsLayout {
        layout: ReelsLayout::Standard,
    })
    .unwrap();
    assert!(p.canvas_follow_active());
    assert_eq!(p.canvas_follow, saved);
}
