use super::*;

#[test]
fn cross_effect_keeps_motion_total_duration_and_imported_audio_at_the_original_clock() {
    let fixture = Fixture::new();
    let source = fixture.0.join("moving.mp4");
    let generated = ffmpeg_command()
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "nullsrc=size=160x90:rate=10:duration=4,geq=lum='16+50*T':cb=128:cr=128",
            "-c:v",
            "libx264",
            "-crf",
            "10",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        generated.status.success(),
        "{}",
        String::from_utf8_lossy(&generated.stderr)
    );
    let music = fixture.0.join("music.wav");
    assert!(
        ffmpeg_command()
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=4",
                "-c:a",
                "pcm_s16le"
            ])
            .arg(&music)
            .status()
            .unwrap()
            .success()
    );
    let original = std::fs::read(&source).unwrap();
    let original_music = std::fs::read(&music).unwrap();
    let mut project = ProjectManifest::new("continuous-export", 4.0, 10);
    project.add_recording_track(TrackKind::Screen, "moving.mp4");
    project.assets.push(ProjectAsset {
        id: "music".into(),
        kind: AssetKind::Audio,
        display_name: Some("music.wav".into()),
        is_element: false,
        generated: false,
        relative_path: "music.wav".into(),
        duration_ticks: 4_000_000,
        waveform: None,
    });
    project
        .apply_edit(EditOperation::AddAssetToTimeline {
            asset_id: "music".into(),
            timeline_start_ticks: 0,
            as_element: false,
        })
        .unwrap();
    project
        .apply_edit(EditOperation::Split {
            clip_id: "clip-screen".into(),
            timeline_ticks: 2_000_000,
        })
        .unwrap();
    let assets = vec![
        ("asset-screen".into(), source.clone()),
        ("music".into(), music.clone()),
    ];
    let baseline = fixture.export(project.clone(), assets.clone(), "baseline.mp4");
    let audio = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Audio)
        .unwrap()
        .clone();
    project
        .apply_edit(EditOperation::SetTransition {
            clip_id: "clip-screen".into(),
            transition: Some(ClipTransition {
                kind: TransitionKind::SwipeLeft,
                duration_ticks: 800_000,
                inserted: false,
                speed_base_duration_ticks: Some(800_000),
            }),
        })
        .unwrap();
    assert_eq!(project.duration_ticks, 4_000_000);
    assert_eq!(
        project
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Audio)
            .unwrap(),
        &audio
    );
    let output = fixture.export(project, assets, "continuous.mp4");
    assert!((probe_media(&output).unwrap().duration_s - 4.0).abs() < 0.12);
    for (at, x) in [(1.7, 20), (1.8, 20), (2.2, 140), (2.3, 140)] {
        let expected = frame(&baseline, at);
        let actual = frame(&output, at);
        let expected = pixel(&expected, 160, x, 45);
        let actual = pixel(&actual, 160, x, 45);
        for channel in 0..3 {
            assert!(
                (i16::from(actual[channel]) - i16::from(expected[channel])).abs() < 6,
                "Live footage froze/retimed during the effect at {at}: {actual:?}, expected {expected:?}"
            );
        }
    }
    for at in [0.2, 1.7, 1.95, 2.1, 2.3, 3.7] {
        assert!(
            rms(&output, at, 0.1) > 0.02,
            "Imported music must remain continuous across the effect"
        );
        assert!(
            (rms(&output, at, 0.1) - rms(&baseline, at, 0.1)).abs() < 0.001,
            "Music timing/gain must not change"
        );
    }
    let samples = |path: &Path| {
        let decoded = ffmpeg_command()
            .args(["-v", "error", "-i"])
            .arg(path)
            .args([
                "-map", "0:a:0", "-f", "f32le", "-ac", "1", "-ar", "48000", "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(decoded.status.success());
        decoded.stdout
    };
    assert_eq!(
        samples(&output),
        samples(&baseline),
        "Video transitions must not change any decoded imported-audio samples"
    );
    assert_eq!(std::fs::read(source).unwrap(), original);
    assert_eq!(std::fs::read(music).unwrap(), original_music);
}

#[test]
fn ten_video_splits_with_effects_export_the_original_duration_and_unbroken_music() {
    let fixture = Fixture::new();
    let source = fixture.video("footage.mp4", "blue", "96x64", 22.0, true);
    let mut project = ProjectManifest::new("ten-cuts-export", 22.0, 10);
    project.add_recording_track(TrackKind::Screen, "footage.mp4");
    project.assets.push(ProjectAsset {
        id: "music".into(),
        kind: AssetKind::Audio,
        display_name: None,
        is_element: false,
        generated: false,
        relative_path: "footage.mp4".into(),
        duration_ticks: 22_000_000,
        waveform: None,
    });
    project
        .apply_edit(EditOperation::AddAssetToTimeline {
            asset_id: "music".into(),
            timeline_start_ticks: 0,
            as_element: false,
        })
        .unwrap();
    for cut in (1..=10).rev() {
        project
            .apply_edit(EditOperation::Split {
                clip_id: "clip-screen".into(),
                timeline_ticks: cut * 2_000_000,
            })
            .unwrap();
    }
    let ids = project.tracks[0]
        .clips
        .iter()
        .take(10)
        .map(|clip| clip.id.clone())
        .collect::<Vec<_>>();
    for (index, id) in ids.into_iter().enumerate() {
        project
            .apply_edit(EditOperation::SetTransition {
                clip_id: id,
                transition: Some(ClipTransition {
                    kind: [
                        TransitionKind::Fade,
                        TransitionKind::SwipeLeft,
                        TransitionKind::SwipeRight,
                        TransitionKind::ZoomIn,
                        TransitionKind::SlideLeft,
                    ][index % 5],
                    duration_ticks: 800_000,
                    inserted: false,
                    speed_base_duration_ticks: Some(800_000),
                }),
            })
            .unwrap();
    }
    assert_eq!(project.duration_ticks, 22_000_000);
    let output = fixture.export(
        project,
        vec![
            ("asset-screen".into(), source.clone()),
            ("music".into(), source),
        ],
        "ten-effects.mp4",
    );
    assert!((probe_media(&output).unwrap().duration_s - 22.0).abs() < 0.12);
    for at in [1.9, 9.9, 19.9, 21.8] {
        assert!(rms(&output, at, 0.1) > 0.02);
    }
}
