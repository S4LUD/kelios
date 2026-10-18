use super::*;

#[test]
fn swipe_reveals_independently_zoomed_endpoints_even_for_the_same_source() {
    let fixture = Fixture::new();
    let source = fixture.0.join("pattern.mp4");
    assert!(
        ffmpeg_command()
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=red:size=160x90:rate=10:duration=2",
                "-vf",
                "drawbox=x=iw/2:y=0:w=iw/2:h=ih:color=blue:t=fill",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p"
            ])
            .arg(&source)
            .status()
            .unwrap()
            .success()
    );
    let original = std::fs::read(&source).unwrap();
    let mut project = ProjectManifest::new("swipe-framing", 2.0, 10);
    project.add_recording_track(TrackKind::Screen, "pattern.mp4");
    project
        .apply_edit(EditOperation::Split {
            clip_id: "clip-screen".into(),
            timeline_ticks: 1_000_000,
        })
        .unwrap();
    project
        .apply_edit(EditOperation::SetTransition {
            clip_id: "clip-screen".into(),
            transition: Some(ClipTransition {
                kind: TransitionKind::SwipeDown,
                duration_ticks: 1_000_000,
                inserted: true,
                speed_base_duration_ticks: None,
            }),
        })
        .unwrap();
    project
        .apply_edit(EditOperation::SetZoomOverride {
            zoom: kelios_project::ZoomOverride {
                id: "outgoing-only".into(),
                start_ticks: 0,
                end_ticks: 1_000_000,
                enter_ticks: 100_000,
                exit_ticks: 0,
                scale_milli: 2000,
                focus_x: 0,
                focus_y: 5000,
            },
        })
        .unwrap();
    let output = fixture.export(
        project,
        vec![("asset-screen".into(), source.clone())],
        "swipe-framing.mp4",
    );
    assert!((probe_media(&output).unwrap().duration_s - 3.0).abs() < 0.12);
    let before = frame(&output, 0.8);
    let middle = frame(&output, 1.5);
    let after = frame(&output, 2.2);
    let red = |p: &[u8]| p[0] > 180 && p[2] < 40;
    let blue = |p: &[u8]| p[2] > 180 && p[0] < 40;
    assert!(
        red(pixel(&before, 160, 145, 45)),
        "Outgoing endpoint should be zoomed into red"
    );
    assert!(
        blue(pixel(&middle, 160, 110, 20)),
        "Top reveal should expose the incoming blue half"
    );
    assert!(
        red(pixel(&middle, 160, 145, 75)),
        "Bottom edge must retain the outgoing zoom during Swipe"
    );
    assert!(
        blue(pixel(&after, 160, 145, 45)),
        "Incoming endpoint should retain its unzoomed blue half"
    );
    assert_eq!(std::fs::read(source).unwrap(), original);
}

#[test]
fn inserted_transition_exports_added_second_and_delays_incoming_playback() {
    let fixture = Fixture::new();
    let red = fixture.video("red.mp4", "red", "160x90", 1.0, true);
    let incoming = fixture.0.join("incoming.mp4");
    assert!(
        ffmpeg_command()
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=blue:size=160x90:rate=10:duration=1",
                "-vf",
                "drawbox=color=lime:t=fill:enable='gte(t,0.5)'",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p"
            ])
            .arg(&incoming)
            .status()
            .unwrap()
            .success()
    );
    let original = std::fs::read(&incoming).unwrap();
    let mut project = ProjectManifest::new("inserted-export", 1.0, 10);
    project.add_recording_track(TrackKind::Screen, "red.mp4");
    project.add_recording_track(TrackKind::SystemAudio, "red.mp4");
    project.assets.push(ProjectAsset {
        id: "incoming".into(),
        kind: AssetKind::Video,
        display_name: None,
        is_element: false,
        generated: false,
        relative_path: "incoming.mp4".into(),
        duration_ticks: 1_000_000,
        waveform: None,
    });
    project
        .apply_edit(EditOperation::AppendAssetToVideoTrack {
            asset_id: "incoming".into(),
        })
        .unwrap();
    project
        .apply_edit(EditOperation::SetTransitions {
            scope: TransitionEditScope::AllCuts {
                track_id: "track-screen".into(),
            },
            transition: Some(ClipTransition {
                speed_base_duration_ticks: None,
                kind: TransitionKind::Fade,
                duration_ticks: 1_000_000,
                inserted: true,
            }),
        })
        .unwrap();
    assert_eq!(project.duration_ticks, 3_000_000);
    for speed in [1000, 2000, 500] {
        let mut project = project.clone();
        project
            .apply_edit(EditOperation::SetTrackSpeed {
                track_id: "track-screen".into(),
                speed_milli: speed,
            })
            .unwrap();
        let rate = f64::from(speed) / 1000.0;
        let output = fixture.export(
            project,
            vec![
                ("asset-screen".into(), red.clone()),
                ("asset-system_audio".into(), red.clone()),
                ("incoming".into(), incoming.clone()),
            ],
            &format!("inserted-{speed}.mp4"),
        );
        assert!((probe_media(&output).unwrap().duration_s - 3.0 / rate).abs() < 0.12);
        let sample = |time| {
            let bytes = frame(&output, time / rate);
            pixel(&bytes, 160, 80, 45).to_vec()
        };
        let before = sample(0.8);
        assert!(before[0] > 180 && before[2] < 35);
        let middle = sample(1.5);
        assert!(
            middle[0] > 50 && middle[2] > 50 && middle[1] < 35,
            "Expected held red/blue blend: {middle:?}"
        );
        let first = sample(2.1);
        assert!(
            first[2] > 180 && first[1] < 35,
            "Incoming must start from blue after transition: {first:?}"
        );
        let later = sample(2.7);
        assert!(
            later[1] > 180 && later[2] < 35,
            "Incoming playback must advance only after transition: {later:?}"
        );
        assert_eq!(std::fs::read(&incoming).unwrap(), original);
    }
}
