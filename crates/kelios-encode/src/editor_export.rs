use super::*;
use kelios_project::{ProjectManifest, TrackKind};
use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

pub struct EditorExportRequest {
    pub project: ProjectManifest,
    pub assets: Vec<(String, PathBuf)>,
    pub destination: PathBuf,
    pub quality: EditorExportQuality,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorExportQuality {
    Standard,
    High,
    Original,
}

impl EditorExportQuality {
    fn maximum_size(self) -> Option<(u32, u32)> {
        match self {
            Self::Standard => Some((1_280, 720)),
            Self::High => Some((1_920, 1_080)),
            Self::Original => None,
        }
    }

    fn crf(self) -> &'static str {
        match self {
            Self::Standard => "24",
            Self::High => "20",
            Self::Original => "18",
        }
    }
}

pub struct EditorExportControl {
    pub cancel: Arc<AtomicBool>,
    pub progress_milli: Arc<AtomicU64>,
}

pub fn export_editor_project(
    request: EditorExportRequest,
    control: EditorExportControl,
) -> Result<()> {
    if control.cancel.load(Ordering::Acquire) {
        bail!("export canceled");
    }
    request.project.validate().map_err(anyhow::Error::msg)?;
    let screen = request
        .project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Screen && !track.clips.is_empty())
        .context("project has no screen video clips to export")?;
    let destination_identity = canonical_identity(&request.destination);
    if request
        .assets
        .iter()
        .any(|(_, path)| canonical_identity(path) == destination_identity)
    {
        bail!("export destination cannot overwrite a source asset");
    }
    let asset_map = request.assets.into_iter().collect::<HashMap<_, _>>();
    let first_asset = request.project.recording_source_asset_id.as_ref().and_then(|id| asset_map.get(id)).or_else(|| screen
        .clips
        .first()
        .and_then(|clip| asset_map.get(&clip.asset_id)))
        .context("first screen asset is unavailable")?;
    let probe = probe_media(first_asset)?;
    let source_width = probe.width.context("could not determine export width")?;
    let source_height = probe.height.context("could not determine export height")?;
    let (width, height) = export_dimensions(source_width, source_height, request.quality);
    let fps = request.project.frame_rate.numerator.max(1) as f64
        / request.project.frame_rate.denominator.max(1) as f64;
    let duration = request.project.duration_seconds();
    control.progress_milli.store(10, Ordering::Release);
    let generated_assets = ExportWorkspace::new()?;
    let (inputs, filter, video_label, audio_label) =
        build_export_graph(super::editor_export_graph::ExportGraphContext {
            project: &request.project,
            assets: &asset_map,
            size: (width, height),
            source_size: (source_width, source_height),
            fps,
            generated_assets: &generated_assets.path,
            cancel: &control.cancel,
            progress_milli: &control.progress_milli,
        })?;
    if control.cancel.load(Ordering::Acquire) {
        bail!("export canceled");
    }
    control.progress_milli.fetch_max(100, Ordering::AcqRel);
    let parent = request
        .destination
        .parent()
        .context("export destination has no parent")?;
    std::fs::create_dir_all(parent)?;
    let temporary = request
        .destination
        .with_extension(format!("{}.partial.mp4", std::process::id()));
    let _ = std::fs::remove_file(&temporary);

    let mut command = ffmpeg_command();
    // The generated ASS file is referenced by basename in the filter script;
    // changing only FFmpeg's working directory avoids Windows drive-colon
    // escaping problems in filter option strings.
    command.current_dir(&generated_assets.path);
    command.args(["-hide_banner", "-v", "error", "-nostdin", "-y"]);
    for input in inputs {
        if input.extension().and_then(|value| value.to_str()) == Some("ffconcat") {
            command.args(["-f", "concat", "-safe", "0"]);
        }
        command.arg("-i").arg(input);
    }
    // Auto-Zoom plans can contain many focus points. A script avoids the
    // Windows command-line length limit while keeping the graph deterministic.
    let filter_script = generated_assets.path.join("editor-filter.ffscript");
    std::fs::write(&filter_script, filter.as_bytes())?;
    command
        .arg("-filter_complex_script")
        .arg(&filter_script)
        .args(["-map", &video_label]);
    if let Some(audio) = audio_label.as_deref() {
        command.args(["-map", audio, "-c:a", "aac", "-b:a", "192k"]);
    } else {
        command.arg("-an");
    }
    command.args([
        "-c:v",
        "libx264",
        "-preset",
        "medium",
        "-crf",
        request.quality.crf(),
        "-pix_fmt",
        "yuv420p",
        "-r",
        &format!("{fps:.6}"),
        "-t",
        &format!("{duration:.6}"),
        "-movflags",
        "+faststart",
        "-map_metadata",
        "-1",
        "-progress",
        "pipe:1",
        "-nostats",
    ]);
    command
        .arg(&temporary)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().context("failed to start editor export")?;
    let stdout = child
        .stdout
        .take()
        .context("export progress pipe is unavailable")?;
    let stderr = drain_stderr(child.stderr.take());
    let progress = control.progress_milli.clone();
    let progress_reader = thread::spawn(move || {
        use std::io::BufRead;
        for line in std::io::BufReader::new(stdout)
            .lines()
            .map_while(|line| line.ok())
        {
            if let Some(value) = line.strip_prefix("out_time_us=")
                && let Ok(micros) = value.parse::<u64>()
            {
                let total = (duration * 1_000_000.0).round().max(1.0) as u64;
                progress.store(100 + micros.saturating_mul(900) / total, Ordering::Release);
            }
        }
    });
    let status = loop {
        if control.cancel.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = progress_reader.join();
            let _ = std::fs::remove_file(&temporary);
            bail!("export canceled");
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        std::thread::sleep(Duration::from_millis(80));
    };
    let _ = progress_reader.join();
    if !status.success() {
        let _ = std::fs::remove_file(&temporary);
        bail!("FFmpeg export failed: {}", stderr_text(&stderr));
    }
    if let Err(error) = validate_output(&temporary) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error).context("export output validation failed");
    }
    if let Err(error) = publish_export(&temporary, &request.destination) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    control.progress_milli.store(1_000, Ordering::Release);
    Ok(())
}

fn export_dimensions(width: u32, height: u32, quality: EditorExportQuality) -> (u32, u32) {
    let width = width.max(2);
    let height = height.max(2);
    let Some((maximum_width, maximum_height)) = quality.maximum_size() else {
        return ((width & !1).max(2), (height & !1).max(2));
    };
    let scale = (maximum_width as f64 / width as f64)
        .min(maximum_height as f64 / height as f64)
        .min(1.0);
    let scaled_width = ((width as f64 * scale).floor() as u32 & !1).max(2);
    let scaled_height = ((height as f64 * scale).floor() as u32 & !1).max(2);
    (scaled_width, scaled_height)
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn exports_a_trimmed_project_with_audio() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-export-test-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.mp4");
        let output = root.join("output.mp4");
        let generated = ffmpeg_command()
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=navy:s=320x180:r=30:d=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&source)
            .status()
            .unwrap();
        assert!(generated.success());
        let mut project = ProjectManifest::new("export-test", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "source.mp4");
        project.add_embedded_audio_track("source.mp4", None);
        project.pointer_overlay = true;
        // A real recording can contain hundreds of pointer samples in only a
        // few seconds. Keep this dense enough to catch FFmpeg expression-depth
        // regressions in the cursor overlay graph.
        project
            .interactions
            .extend((0_u64..187).map(|index| kelios_project::InteractionEvent {
                at_ticks: 100_000 + index * 4_000,
                kind: kelios_project::InteractionKind::CursorMove,
                x: 2_000 + ((index * 31) % 6_000) as u16,
                y: 2_000 + ((index * 17) % 6_000) as u16,
                cursor: kelios_project::CursorAppearance::Arrow,
            }));
        project.interactions.push(kelios_project::InteractionEvent {
            at_ticks: 250_000,
            kind: kelios_project::InteractionKind::Click,
            x: 7_500,
            y: 2_500,
            cursor: kelios_project::CursorAppearance::Arrow,
        });
        project
            .interactions
            .sort_by_key(|interaction| interaction.at_ticks);
        project.auto_zoom = kelios_project::AutoZoomPlan::generate(
            kelios_project::AutoZoomSettings::default(),
            &project.interactions,
            project.duration_ticks,
        );
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![
                    (String::from("asset-screen"), source.clone()),
                    (String::from("asset-embedded_audio"), source),
                ],
                destination: output.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        let probe = probe_media(&output).unwrap();
        assert!((probe.duration_s - 1.0).abs() < 0.1);
        assert_eq!((probe.width, probe.height), (Some(320), Some(180)));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exports_visible_transcript_captions() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-caption-export-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.mp4");
        let output = root.join("output.mp4");
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=black:s=320x180:r=30:d=1",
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
        let mut project = ProjectManifest::new("captions", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "source.mp4");
        project.transcripts.push(kelios_project::TranscriptTrack {
            id: String::from("captions"),
            language: String::from("en"),
            source_track_id: None,
            segments: vec![kelios_project::TranscriptSegment {
                id: String::from("segment"),
                start_ticks: 100_000,
                end_ticks: 900_000,
                linked_media: false,
                words: vec![kelios_project::TranscriptWord {
                    id: String::from("word"),
                    text: String::from("HELLO"),
                    start_ticks: 100_000,
                    end_ticks: 900_000,
                }],
            }],
        });
        project.captions_enabled = true;
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![(String::from("asset-screen"), source)],
                destination: output.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        let frame = ffmpeg_command()
            .args(["-v", "error", "-ss", "0.5", "-i"])
            .arg(&output)
            .args([
                "-frames:v",
                "1",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(frame.status.success());
        assert!(frame.stdout.iter().any(|channel| *channel > 200));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exports_square_canvas_with_background_and_padding() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-canvas-export-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.mp4");
        let output = root.join("output.mp4");
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=navy:s=320x180:r=30:d=1",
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
        let mut project = ProjectManifest::new("square-canvas", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "source.mp4");
        project.output_canvas = kelios_project::OutputCanvas {
            aspect: kelios_project::OutputAspect::Square,
            background_rgb: 0xFF0000,
            padding_percent: 10,
        };
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![(String::from("asset-screen"), source)],
                destination: output.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        let probe = probe_media(&output).unwrap();
        assert_eq!((probe.width, probe.height), (Some(400), Some(400)));
        let frame = ffmpeg_command()
            .args(["-v", "error", "-ss", "0.5", "-i"])
            .arg(&output)
            .args([
                "-frames:v",
                "1",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(frame.status.success());
        assert!(frame.stdout.len() >= 400 * 400 * 3);
        let corner = &frame.stdout[..3];
        let center = &frame.stdout[(200 * 400 + 200) * 3..(200 * 400 + 200) * 3 + 3];
        assert!(corner[0] > 200 && corner[1] < 60 && corner[2] < 60);
        assert!(center[0] < 80 && center[2] > center[0]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exports_sped_video_track_with_synced_audio() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-speed-export-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.mp4");
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=s=320x180:r=30:d=4",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:duration=4",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p",
                    "-c:a",
                    "aac",
                    "-shortest",
                ])
                .arg(&source)
                .status()
                .unwrap()
                .success()
        );
        let mut project = ProjectManifest::new("speed-export", 4.0, 30);
        project.add_recording_track(TrackKind::Screen, "source.mp4");
        project.add_embedded_audio_track("source.mp4", None);
        project
            .apply_edit(kelios_project::EditOperation::Split {
                clip_id: String::from("clip-screen"),
                timeline_ticks: 2_000_000,
            })
            .unwrap();
        let track_id = project
            .tracks
            .iter()
            .find(|track| track.kind == kelios_project::TrackKind::Screen)
            .unwrap()
            .id
            .clone();
        for speed_milli in [250u16, 500, 1_000, 2_000, 3_000] {
            let mut edited = project.clone();
            edited
                .apply_edit(kelios_project::EditOperation::SetTrackSpeed {
                    track_id: track_id.clone(),
                    speed_milli,
                })
                .unwrap();
            let output = root.join(format!("output-{speed_milli}.mp4"));
            export_editor_project(
                EditorExportRequest {
                    project: edited,
                    assets: vec![
                        (String::from("asset-screen"), source.clone()),
                        (String::from("asset-embedded_audio"), source.clone()),
                    ],
                    destination: output.clone(),
                    quality: EditorExportQuality::Original,
                },
                EditorExportControl {
                    cancel: Arc::new(AtomicBool::new(false)),
                    progress_milli: Arc::new(AtomicU64::new(0)),
                },
            )
            .unwrap();
            let probe = probe_media(&output).unwrap();
            let expected = 4.0 / (f64::from(speed_milli) / 1_000.0);
            assert!(
                (probe.duration_s - expected).abs() < 0.1,
                "speed {speed_milli}"
            );
            assert!(probe.has_audio);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exports_imported_video_and_faded_audio_tracks() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-import-export-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let screen = root.join("screen.mp4");
        let imported = root.join("imported.mp4");
        let output = root.join("output.mp4");
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=black:s=320x180:r=30:d=1",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p"
                ])
                .arg(&screen)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=red:s=160x90:r=30:d=1",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=880:duration=1",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p",
                    "-c:a",
                    "aac",
                    "-shortest"
                ])
                .arg(&imported)
                .status()
                .unwrap()
                .success()
        );

        let mut project = ProjectManifest::new("import-export-test", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.assets.push(kelios_project::ProjectAsset {
            id: String::from("asset-import-video"),
            kind: kelios_project::AssetKind::Video,
            display_name: Some(String::from("imported.mp4")),
            is_element: false,
            generated: false,
            relative_path: String::from("imported.mp4"),
            duration_ticks: 1_000_000,
            waveform: None,
        });
        project.assets.push(kelios_project::ProjectAsset {
            id: String::from("asset-import-audio"),
            kind: kelios_project::AssetKind::Audio,
            display_name: Some(String::from("imported.mp4")),
            is_element: false,
            generated: false,
            relative_path: String::from("imported.mp4"),
            duration_ticks: 1_000_000,
            waveform: None,
        });
        project
            .apply_edit(kelios_project::EditOperation::AddAssetToTimeline {
                asset_id: String::from("asset-import-video"),
                timeline_start_ticks: 0,
                as_element: false,
            })
            .unwrap();
        project
            .apply_edit(kelios_project::EditOperation::AddAssetToTimeline {
                asset_id: String::from("asset-import-audio"),
                timeline_start_ticks: 0,
                as_element: false,
            })
            .unwrap();
        let audio_clip = project
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Audio)
            .unwrap()
            .clips[0]
            .id
            .clone();
        project
            .apply_edit(kelios_project::EditOperation::SetAudioFades {
                clip_id: audio_clip,
                fade_in_ticks: 200_000,
                fade_out_ticks: 200_000,
            })
            .unwrap();
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![
                    (String::from("asset-screen"), screen),
                    (String::from("asset-import-video"), imported.clone()),
                    (String::from("asset-import-audio"), imported),
                ],
                destination: output.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        let probe = probe_media(&output).unwrap();
        assert!(probe.has_audio);
        assert!((probe.duration_s - 1.0).abs() < 0.1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exports_animated_elements() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-elements-export-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let screen = root.join("screen.mp4");
        let element = root.join("element.png");
        let output = root.join("output.mp4");
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=s=320x180:r=30:d=2",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p",
                ])
                .arg(&screen)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=yellow:s=80x80:d=0.1",
                    "-frames:v",
                    "1",
                ])
                .arg(&element)
                .status()
                .unwrap()
                .success()
        );
        let mut project = ProjectManifest::new("elements-export-test", 2.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project
            .apply_edit(kelios_project::EditOperation::Split {
                clip_id: String::from("clip-screen"),
                timeline_ticks: 1_000_000,
            })
            .unwrap();
        project.assets.push(kelios_project::ProjectAsset {
            id: String::from("asset-element"),
            kind: kelios_project::AssetKind::Image,
            display_name: Some(String::from("Star")),
            is_element: true,
            generated: true,
            relative_path: String::from("element.png"),
            duration_ticks: 1_000_000,
            waveform: None,
        });
        project
            .apply_edit(kelios_project::EditOperation::AddAssetToTimeline {
                asset_id: String::from("asset-element"),
                timeline_start_ticks: 500_000,
                as_element: true,
            })
            .unwrap();
        let element_clip = project
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Stickers)
            .unwrap()
            .clips[0]
            .id
            .clone();
        project
            .apply_edit(kelios_project::EditOperation::SetElementVisual {
                clip_id: element_clip,
                position_x_milli: 200,
                position_y_milli: -100,
                scale_milli: 500,
                opacity_milli: 900,
                rotation_milli_degrees: 15_000,
                entrance_animation: kelios_project::ElementAnimation::Scale,
                exit_animation: kelios_project::ElementAnimation::Fade,
                animation_duration_ticks: 200_000,
            })
            .unwrap();
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![
                    (String::from("asset-screen"), screen),
                    (String::from("asset-element"), element),
                ],
                destination: output.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        let probe = probe_media(&output).unwrap();
        assert!((probe.duration_s - 2.0).abs() < 0.1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exported_camera_movements_and_all_three_shapes_match_recorded_layouts() {
        let workspace = ExportWorkspace::new().unwrap();
        let screen = workspace.path.join("screen.mp4");
        let camera = workspace.path.join("camera.mp4");
        let output = workspace.path.join("output.mp4");
        for (color, path) in [("black", &screen), ("red", &camera)] {
            assert!(
                ffmpeg_command()
                    .args(["-v", "error", "-f", "lavfi", "-i"])
                    .arg(format!("color=c={color}:s=320x180:r=30:d=1"))
                    .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
                    .arg(path)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let mut project = ProjectManifest::new("camera-movement-export", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.add_recording_track(TrackKind::Camera, "camera.mp4");
        let clips = &mut project.tracks[1].clips;
        clips[0].duration_ticks = 333_333;
        clips[0].visual.mask = kelios_project::VisualMask::Circle;
        clips[0].visual.composition = Some(kelios_project::CompositionRect {
            x_milli: 100,
            y_milli: 100,
            width_milli: 200,
            height_milli: 356,
        });
        let mut moved = clips[0].clone();
        moved.id = String::from("camera-moved");
        moved.timeline_start_ticks = 333_333;
        moved.source_start_ticks = 333_333;
        moved.visual.mask = kelios_project::VisualMask::None;
        moved.visual.composition = Some(kelios_project::CompositionRect {
            x_milli: 625,
            y_milli: 100,
            width_milli: 300,
            height_milli: 300,
        });
        let mut portrait = moved.clone();
        portrait.id = String::from("camera-portrait");
        portrait.timeline_start_ticks = 666_666;
        portrait.source_start_ticks = 666_666;
        portrait.duration_ticks = 333_334;
        portrait.visual.composition = Some(kelios_project::CompositionRect {
            x_milli: 400,
            y_milli: 300,
            width_milli: 169,
            height_milli: 533,
        });
        clips.push(moved);
        clips.push(portrait);
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![
                    (String::from("asset-screen"), screen),
                    (String::from("asset-camera"), camera),
                ],
                destination: output.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        // Circle corner is transparent; landscape/portrait corners are solid.
        // Portrait extends downwards, not into the old landscape footprint.
        for (time, red_x, red_y, black_x, black_y) in [
            ("0.2", 64, 50, 34, 20),
            ("0.5", 202, 20, 64, 50),
            ("0.8", 130, 140, 245, 30),
        ] {
            let frame = ffmpeg_command()
                .args(["-v", "error", "-ss", time, "-i"])
                .arg(&output)
                .args([
                    "-frames:v",
                    "1",
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "rgb24",
                    "pipe:1",
                ])
                .output()
                .unwrap();
            assert!(frame.status.success());
            assert_eq!(frame.stdout.len(), 320 * 180 * 3);
            let red = (red_y * 320 + red_x) * 3;
            let black = (black_y * 320 + black_x) * 3;
            assert!(
                frame.stdout[red] > 180 && frame.stdout[red + 1] < 60,
                "camera missing at {time}"
            );
            assert!(
                frame.stdout[black] < 40,
                "old camera position persisted at {time}"
            );
        }
    }

    #[test]
    fn exports_a_composited_circle_camera() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-camera-export-test-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.mp4");
        let output = root.join("output.mp4");
        let generated = ffmpeg_command()
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=320x180:r=30:d=1",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&source)
            .status()
            .unwrap();
        assert!(generated.success());
        let mut project = ProjectManifest::new("camera-export-test", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "source.mp4");
        project.add_recording_track(TrackKind::Camera, "source.mp4");
        let camera = project
            .tracks
            .iter_mut()
            .find(|track| track.kind == TrackKind::Camera)
            .unwrap();
        camera.clips[0].visual.composition = Some(kelios_project::CompositionRect {
            x_milli: 700,
            y_milli: 650,
            width_milli: 250,
            height_milli: 300,
        });
        camera.clips[0].visual.mask = kelios_project::VisualMask::Circle;
        camera.clips[0].duration_ticks = 500_000;
        let mut rectangle = camera.clips[0].clone();
        rectangle.id = String::from("clip-camera-layout-1");
        rectangle.timeline_start_ticks = 500_000;
        rectangle.source_start_ticks = 500_000;
        rectangle.visual.mask = kelios_project::VisualMask::None;
        rectangle.visual.composition = Some(kelios_project::CompositionRect {
            x_milli: 650,
            y_milli: 700,
            width_milli: 300,
            height_milli: 250,
        });
        camera.clips.push(rectangle);
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![
                    (String::from("asset-screen"), source.clone()),
                    (String::from("asset-camera"), source),
                ],
                destination: output.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        assert!(output.metadata().unwrap().len() > 1_024);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exports_annotation_snapshots_into_the_video() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-annotation-export-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.mp4");
        let annotations = root.join("annotations.json");
        let output = root.join("output.mp4");
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=black:s=320x180:r=30:d=1",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p",
                ])
                .arg(&source)
                .status()
                .unwrap()
                .success()
        );
        let document = kelios_project::AnnotationDocument {
            version: 1,
            snapshots: vec![kelios_project::AnnotationSnapshot {
                at_ticks: 0,
                view_box: kelios_project::AnnotationViewBox::default(),
                strokes: vec![kelios_project::AnnotationStroke {
                    id: 1,
                    tool: kelios_project::AnnotationTool::Line,
                    color: [255, 0, 0, 255],
                    width_milli: 30,
                    points: vec![
                        kelios_project::AnnotationPoint { x: 1_000, y: 5_000 },
                        kelios_project::AnnotationPoint { x: 9_000, y: 5_000 },
                    ],
                }],
            }],
        };
        std::fs::write(&annotations, serde_json::to_vec(&document).unwrap()).unwrap();
        let mut project = ProjectManifest::new("annotation-export-test", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "source.mp4");
        project.add_recording_track(TrackKind::Annotations, "annotations.json");
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![
                    (String::from("asset-screen"), source),
                    (String::from("asset-annotations"), annotations),
                ],
                destination: output.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        let pixel = ffmpeg_command()
            .args(["-v", "error", "-ss", "0.5", "-i"])
            .arg(&output)
            .args([
                "-vf",
                "crop=2:2:160:90",
                "-frames:v",
                "1",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(pixel.status.success());
        assert!(pixel.stdout.len() >= 3);
        assert!(pixel.stdout[0] > 150 && pixel.stdout[0] > pixel.stdout[1] * 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn export_quality_downscales_without_upscaling() {
        assert_eq!(
            export_dimensions(3_840, 2_160, EditorExportQuality::Standard),
            (1_280, 720)
        );
        assert_eq!(
            export_dimensions(3_840, 2_160, EditorExportQuality::High),
            (1_920, 1_080)
        );
        assert_eq!(
            export_dimensions(1_366, 768, EditorExportQuality::High),
            (1_366, 768)
        );
        assert_eq!(
            export_dimensions(1_081, 1_921, EditorExportQuality::Original),
            (1_080, 1_920)
        );
    }
}

fn canonical_identity(path: &Path) -> PathBuf {
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    #[cfg(windows)]
    return PathBuf::from(resolved.to_string_lossy().to_lowercase());
    #[cfg(not(windows))]
    resolved
}

struct ExportWorkspace {
    path: PathBuf,
}

impl ExportWorkspace {
    fn new() -> Result<Self> {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "kelios-editor-export-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).context("could not create export workspace")?;
        Ok(Self { path })
    }
}

impl Drop for ExportWorkspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn publish_export(temporary: &Path, destination: &Path) -> Result<()> {
    if !destination.exists() {
        return std::fs::rename(temporary, destination)
            .with_context(|| format!("failed to publish {}", destination.display()));
    }
    let backup = destination.with_extension(format!("export-backup.{}", std::process::id()));
    let _ = std::fs::remove_file(&backup);
    std::fs::rename(destination, &backup).with_context(|| {
        format!(
            "failed to prepare {} for replacement",
            destination.display()
        )
    })?;
    if let Err(error) = std::fs::rename(temporary, destination) {
        let _ = std::fs::rename(&backup, destination);
        return Err(error).with_context(|| format!("failed to publish {}", destination.display()));
    }
    let _ = std::fs::remove_file(backup);
    Ok(())
}

fn build_export_graph(
    context: super::editor_export_graph::ExportGraphContext<'_>,
) -> Result<(Vec<PathBuf>, String, String, Option<String>)> {
    super::editor_export_graph::build_export_graph(context)
}
