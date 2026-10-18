use super::*;
use kelios_project::VideoAdjustments;

pub(super) fn adjustment_filters(
    settings: VideoAdjustments,
    generated_assets: &Path,
) -> Result<String> {
    adjustment_filters_named(settings, generated_assets, "video-adjustments")
}

pub(super) fn adjustment_filters_named(settings: VideoAdjustments, generated_assets: &Path, name:&str) -> Result<String> {
    if settings.neutral() {
        return Ok(String::new());
    }
    std::fs::write(
        generated_assets.join(format!("{name}.cube")),
        settings.cube(),
    )?;
    let mut filters = String::from(",format=gbrp");
    if settings.sharpness != 0 {
        // FFmpeg's convolution matrix is integer-valued. Scale the complete
        // kernel, including its center, instead of truncating fractional taps.
        let strength = i32::from(settings.sharpness);
        let matrix = format!(
            "0 {} 0 {} {} {} 0 {} 0",
            -strength,
            -strength,
            200 + strength * 4,
            -strength,
            -strength
        );
        filters.push_str(&format!(",convolution=0m='{matrix}':1m='{matrix}':2m='{matrix}':0rdiv=0.005:1rdiv=0.005:2rdiv=0.005"));
    }
    filters.push_str(&format!(",lut3d=file={name}.cube:interp=trilinear"));
    Ok(filters)
}

pub(super) fn append_spatial_filters(
    settings: VideoAdjustments, size: (u32,u32), fps: f64, sequence: usize,
    directory: &Path, inputs: &mut Vec<PathBuf>, graph: &mut Vec<String>, mut label: String,
) -> Result<String> {
    let (width, height) = size;
    for (kind, enabled) in [("vignette", settings.vignette != 0), ("grain", settings.grain != 0)] {
        if !enabled { continue; }
        let intensity = if kind == "vignette" { settings.vignette } else { settings.grain };
        let path = directory.join(format!("{kind}-v3-{intensity}-{width}x{height}.png"));
        if !path.exists() {
            let mut image = tiny_skia::Pixmap::new(width,height).context("spatial adjustment texture is too large")?;
            for (index, pixel) in image.data_mut().chunks_exact_mut(4).enumerate() {
                let (mask, noise) = settings.spatial_factors(index as u32 % width, index as u32 / width, width, height);
                let value = if kind == "vignette" { mask } else { noise };
                pixel.copy_from_slice(&[value,value,value,255]);
            }
            image.save_png(&path).context("could not save spatial adjustment texture")?;
        }
        let input = inputs.iter().position(|existing| existing == &path).unwrap_or_else(|| {
            let index = inputs.len(); inputs.push(path); index
        });
        let texture = format!("{kind}texture{sequence}"); let output = format!("{kind}out{sequence}");
        graph.push(format!("[{input}:v:0]loop=loop=-1:size=1:start=0,setpts=N/{fps:.9}/TB,format=gbrp[{texture}]"));
        // Same bounded, tone-aware response as the GPU and thumbnail paths.
        let blend = if kind == "vignette" { "all_mode=multiply" } else { "all_expr='A+(B-128)*4*(A/255)*(1-A/255)'" };
        graph.push(format!("[{label}][{texture}]blend={blend}:shortest=1[{output}]"));
        label = output;
    }
    Ok(label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kelios_project::VideoAdjustmentProperty;

    fn workspace() -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-adjustment-filter-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn rendered(settings: VideoAdjustments, root: &Path) -> Vec<u8> {
        // Neutral fixtures also pass through the identity LUT so comparisons
        // do not accidentally measure different YUV/RGB conversion paths.
        let color_settings=if settings.neutral() {VideoAdjustments {grain:1,..settings}} else {settings};
        let filters = adjustment_filters(color_settings, root).unwrap();
        let mut inputs = Vec::new();
        let mut graph = vec![format!("[0:v]format=rgb24{filters}[adjusted]")];
        // Input zero is the lavfi fixture; reserve its index before textures.
        inputs.push(PathBuf::from("fixture"));
        let output_label = append_spatial_filters(settings, (64,48), 1.0, 0, root, &mut inputs, &mut graph, "adjusted".into()).unwrap();
        graph.push(format!("[{output_label}]format=rgb24[out]"));
        let mut command = ffmpeg_command();
        command.current_dir(root).args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=64x48:rate=1:duration=1"]);
        for path in inputs.iter().skip(1) { command.arg("-i").arg(path); }
        let result = command.args(["-filter_complex", &graph.join(";"), "-map", "[out]", "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
            .output().expect("FFmpeg fixture must run");
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(result.stdout.len(), 64 * 48 * 3);
        result.stdout
    }

    #[test]
    fn every_adjustment_renders_and_changes_real_ffmpeg_pixels() {
        let root = workspace();
        let baseline = rendered(VideoAdjustments::default(), &root);
        for (property, _) in VideoAdjustmentProperty::ALL {
            let mut settings = VideoAdjustments::default();
            settings.set(property, 75);
            let pixels = rendered(settings, &root);
            assert_ne!(
                pixels, baseline,
                "{property:?} must change pixels, not only UI state"
            );
        }
        let mut extreme = VideoAdjustments::default();
        for (property, _) in VideoAdjustmentProperty::ALL {
            extreme.set(property, 100);
        }
        rendered(extreme, &root);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn export_cube_contains_exactly_the_shared_gpu_lut() {
        let root = workspace();
        let settings = VideoAdjustments {
            exposure: 30,
            vibrance: 60,
            shadows: -20,
            ..Default::default()
        };
        adjustment_filters(settings, &root).unwrap();
        let cube = std::fs::read_to_string(root.join("video-adjustments.cube")).unwrap();
        let rows: Vec<_> = cube.lines().skip(4).collect();
        assert_eq!(rows.len(), 17 * 17 * 17);
        for (row, rgba) in rows.iter().zip(settings.lut().chunks_exact(4)) {
            for (value, expected) in row.split_whitespace().zip(rgba[..3].iter()) {
                assert!(
                    (value.parse::<f64>().unwrap() * 255.0 - f64::from(*expected)).abs() < 1e-6
                );
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn grain_export_matches_shared_noise_and_protects_shadows() {
        let root = workspace();
        let baseline = rendered(VideoAdjustments::default(), &root);
        let settings = VideoAdjustments { grain:100, ..Default::default() };
        let pixels = rendered(settings, &root);
        for (index, (before, after)) in baseline.chunks_exact(3).zip(pixels.chunks_exact(3)).enumerate() {
            let noise = f64::from(settings.spatial_factors(index as u32%64,index as u32/64,64,48).1)-128.0;
            for channel in 0..3 {
                let base=f64::from(before[channel]);
                let expected=base+noise*4.0*(base/255.0)*(1.0-base/255.0);
                assert!((f64::from(after[channel])-expected).abs()<=2.0,"Export must match the preview response at pixel {index}, channel {channel}: before={}, after={}, noise={noise}, expected={expected}",before[channel],after[channel]);
                if before[channel]==0 || before[channel]==255 {assert_eq!(before[channel],after[channel]);}
            }
        }
        assert_eq!(pixels,rendered(settings,&root),"Repeated renders must not shimmer");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn sharpness_preserves_flat_regions_instead_of_brightening_them() {
        let root = workspace();
        let settings = VideoAdjustments {
            sharpness: 100,
            ..Default::default()
        };
        let filters = adjustment_filters(settings, &root).unwrap();
        let result = ffmpeg_command()
            .current_dir(&root)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=gray:size=32x32:duration=1",
                "-vf",
                &format!("format=rgb24{filters},format=rgb24"),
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
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(
            result
                .stdout
                .iter()
                .all(|value| (i16::from(*value) - 128).abs() <= 2)
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn adjusted_project_exports_after_split_and_speed_without_touching_source() {
        use kelios_project::{EditOperation, ProjectManifest, TrackKind};
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
        let root = workspace();
        let source = root.join("source.mp4");
        let destination = root.join("edited.mp4");
        let generated = ffmpeg_command()
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=64x48:rate=10:duration=1",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&source)
            .status()
            .unwrap();
        assert!(generated.success());
        let original_bytes = std::fs::read(&source).unwrap();
        let mut project = ProjectManifest::new("enhanced-export", 1.0, 10);
        project.add_recording_track(TrackKind::Screen, "source.mp4");
        for (property, _) in VideoAdjustmentProperty::ALL {
            project
                .apply_edit(EditOperation::SetVideoAdjustment {
                    property,
                    value: 35,
                })
                .unwrap();
        }
        project
            .apply_edit(EditOperation::Split {
                clip_id: String::from("clip-screen"),
                timeline_ticks: 500_000,
            })
            .unwrap();
        project
            .apply_edit(EditOperation::SetTrackSpeed {
                track_id: String::from("track-screen"),
                speed_milli: 2000,
            })
            .unwrap();
        let asset_id = project.assets[0].id.clone();
        let progress = Arc::new(AtomicU64::new(0));
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![(asset_id, source.clone())],
                destination: destination.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: progress.clone(),
            },
        )
        .unwrap();
        assert!(destination.is_file());
        assert_eq!(probe_media(&destination).unwrap().width, Some(64));
        assert_eq!(std::fs::read(source).unwrap(), original_bytes);
        assert_eq!(progress.load(Ordering::Acquire), 1000);
        std::fs::remove_dir_all(root).unwrap();
    }
}
