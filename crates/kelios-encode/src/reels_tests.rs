use super::*;
use kelios_project::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64},
};

fn frame(path: &Path, time: f64) -> Vec<u8> {
    let output = ffmpeg_command()
        .args(["-v", "error", "-ss", &time.to_string(), "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}
fn audio(path: &Path) -> Vec<u8> {
    let output = ffmpeg_command()
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-vn", "-f", "f32le", "-acodec", "pcm_f32le", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    output.stdout
}
fn export(p: &ProjectManifest, assets: &[(String, PathBuf)], out: &Path) {
    export_editor_project(
        EditorExportRequest {
            project: p.clone(),
            assets: assets.to_vec(),
            destination: out.into(),
            quality: EditorExportQuality::Original,
        },
        EditorExportControl {
            cancel: Arc::new(AtomicBool::new(false)),
            progress_milli: Arc::new(AtomicU64::new(0)),
        },
    )
    .unwrap();
}

#[test]
fn reels_pixels_camera_gaps_speed_and_audio_match_the_shared_layout() {
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main.mp4");
    let camera = dir.path().join("camera.mp4");
    let made = ffmpeg_command()
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "nullsrc=size=160x90:rate=10:duration=4,geq=r=255*X/W:g=80:b=255-255*X/W",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=4",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ])
        .arg(&main)
        .output()
        .unwrap();
    assert!(made.status.success());
    let made = ffmpeg_command()
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=red:size=100x100:rate=10:duration=4",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&camera)
        .output()
        .unwrap();
    assert!(made.status.success());
    let main_before = std::fs::read(&main).unwrap();
    let camera_before = std::fs::read(&camera).unwrap();
    let mut original = ProjectManifest::new("reels-export", 4.0, 10);
    original.add_recording_track(TrackKind::Screen, "main.mp4");
    original.add_recording_track(TrackKind::Camera, "camera.mp4");
    original.add_recording_track(TrackKind::Audio, "main.mp4");
    original
        .apply_edit(EditOperation::Split {
            clip_id: "clip-screen".into(),
            timeline_ticks: 2_000_000,
        })
        .unwrap();
    original
        .apply_edit(EditOperation::SetTransitions {
            scope: TransitionEditScope::AllCuts {
                track_id: "track-screen".into(),
            },
            transition: Some(ClipTransition {
                kind: TransitionKind::Fade,
                duration_ticks: 400_000,
                inserted: false,
                speed_base_duration_ticks: None,
            }),
        })
        .unwrap();
    let clip = &mut original
        .tracks
        .iter_mut()
        .find(|t| t.kind == TrackKind::Camera)
        .unwrap()
        .clips[0];
    clip.timeline_start_ticks = 1_000_000;
    clip.duration_ticks = 1_000_000;
    clip.visual.mask = VisualMask::Circle;
    clip.visual.composition = Some(CompositionRect {
        x_milli: 800,
        y_milli: 800,
        width_milli: 100,
        height_milli: 100,
    });
    let assets = vec![
        ("asset-screen".into(), main.clone()),
        ("asset-camera".into(), camera.clone()),
        ("asset-audio".into(), main.clone()),
    ];
    for speed in [1000, 3000] {
        let mut p = original.clone();
        p.apply_edit(EditOperation::SetTrackSpeed {
            track_id: "track-screen".into(),
            speed_milli: speed,
        })
        .unwrap();
        // Establish an intentional camera gap after the linked speed edit.
        let clip = &mut p
            .tracks
            .iter_mut()
            .find(|t| t.kind == TrackKind::Camera)
            .unwrap()
            .clips[0];
        clip.timeline_start_ticks = 1_000_000 * 1000 / u64::from(speed);
        clip.duration_ticks = 1_000_000 * 1000 / u64::from(speed);
        clip.source_duration_ticks = Some(1_000_000);
        let mut second = clip.clone();
        second.id = "second-camera".into();
        second.timeline_start_ticks = 3_000_000 * 1000 / u64::from(speed);
        second.duration_ticks = 500_000 * 1000 / u64::from(speed);
        second.source_start_ticks = 2_000_000;
        second.source_duration_ticks = Some(500_000);
        let camera_track = p
            .tracks
            .iter_mut()
            .find(|t| t.kind == TrackKind::Camera)
            .unwrap();
        camera_track.clips.truncate(1);
        camera_track.clips.push(second);
        let baseline = dir.path().join(format!("baseline-{speed}.mp4"));
        export(&p, &assets, &baseline);
        let original_audio = audio(&baseline);
        let original_duration = probe_media(&baseline).unwrap().duration_s;
        let before = p.clone();
        for layout in [ReelsLayout::CameraTop, ReelsLayout::CameraBottom] {
            p.apply_edit(EditOperation::SetReelsLayout { layout })
                .unwrap();
            let output = dir.path().join(format!("{layout:?}-{speed}.mp4"));
            export(&p, &assets, &output);
            let probe = probe_media(&output).unwrap();
            let (w, h) = (probe.width.unwrap(), probe.height.unwrap());
            assert_eq!((w, h), p.output_canvas.dimensions(160, 90));
            assert!((probe.duration_s - original_duration).abs() < 0.11);
            assert_eq!(
                audio(&output),
                original_audio,
                "Layout must not alter imported audio"
            );
            let camera = p.reels_camera_clips().next().unwrap();
            let camera_start = camera.timeline_start_ticks as f64 / 1e6;
            let camera_duration = camera.duration_ticks as f64 / 1e6;
            for (time, active) in [
                (camera_start * 0.5, false),
                (camera_start + camera_duration * 0.5, true),
                (camera_start + camera_duration + 0.15, false),
                (3.25 * 1000.0 / f64::from(speed), true),
                (3.7 * 1000.0 / f64::from(speed), false),
            ] {
                let pixels = frame(&output, time);
                let sample = |y: u32| &pixels[((y * w + w / 2) * 3) as usize..][..3];
                for (y, is_top) in [(h / 4, true), (h * 3 / 4, false)] {
                    let rgb = sample(y);
                    let red = active && (is_top == (layout == ReelsLayout::CameraTop));
                    if red {
                        assert!(
                            rgb[0] > 200 && rgb[1] < 30 && rgb[2] < 30,
                            "Camera region missing: {rgb:?}, {layout:?}, speed {speed}, time {time}, y {y}"
                        );
                    } else {
                        assert!(
                            rgb[1] > 50 && rgb[2] > 60,
                            "Full video fallback or main region missing: {rgb:?}, {layout:?}, speed {speed}, time {time}, y {y}"
                        );
                    }
                }
            }
            assert_eq!(p.tracks, before.tracks);
            assert_eq!(p.duration_ticks, before.duration_ticks);
        }
        let track = p
            .tracks
            .iter_mut()
            .find(|t| t.kind == TrackKind::Camera)
            .unwrap();
        track.muted = true;
        let output = dir.path().join(format!("muted-{speed}.mp4"));
        export(&p, &assets, &output);
        let probe = probe_media(&output).unwrap();
        let pixels = frame(&output, 0.5);
        let w = probe.width.unwrap();
        let h = probe.height.unwrap();
        assert!(
            pixels[((h / 4 * w + w / 2) * 3 + 1) as usize] > 50,
            "Hidden camera must not reserve an empty half"
        );
    }
    assert_eq!(std::fs::read(main).unwrap(), main_before);
    assert_eq!(std::fs::read(camera).unwrap(), camera_before);
}
