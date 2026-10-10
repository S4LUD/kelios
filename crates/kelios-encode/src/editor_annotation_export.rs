use anyhow::{Context, Result};
use kelios_project::{
    ANNOTATION_COORDINATE_MAX, AnnotationDocument, AnnotationSnapshot, AnnotationStroke,
    AnnotationTool, AssetKind, ProjectManifest, TrackKind,
};
use std::{
    collections::HashMap,
    fmt::Write as _,
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};
use tiny_skia::{LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Stroke, Transform};

#[derive(Clone)]
struct TimedScene {
    at_ticks: u64,
    snapshot: Option<AnnotationSnapshot>,
}

pub(super) fn prepare_annotation_input(
    project: &ProjectManifest,
    assets: &HashMap<String, PathBuf>,
    width: u32,
    height: u32,
    directory: &std::path::Path,
    cancel: &AtomicBool,
    progress_milli: &AtomicU64,
) -> Result<Option<PathBuf>> {
    let mut scenes = vec![TimedScene {
        at_ticks: 0,
        snapshot: None,
    }];
    for track in project
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Annotations && !track.muted)
    {
        for clip in &track.clips {
            if cancel.load(Ordering::Acquire) {
                anyhow::bail!("export canceled");
            }
            let Some(asset) = project
                .assets
                .iter()
                .find(|asset| asset.id == clip.asset_id && asset.kind == AssetKind::Annotations)
            else {
                continue;
            };
            let path = assets
                .get(&asset.id)
                .with_context(|| format!("annotation asset {} is unavailable", asset.id))?;
            let document: AnnotationDocument = if let Some(edited)=project.drawing_document(&asset.id) {
                edited.clone()
            } else { serde_json::from_slice(
                &std::fs::read(path)
                    .with_context(|| format!("could not read {}", path.display()))?,
            )
            .with_context(|| format!("could not parse {}", path.display()))? };
            append_clip_scenes(&mut scenes, clip, &document);
        }
    }
    scenes.push(TimedScene {
        at_ticks: project.duration_ticks,
        snapshot: None,
    });
    scenes.sort_by_key(|scene| scene.at_ticks);
    scenes.dedup_by(|later, earlier| {
        if later.at_ticks == earlier.at_ticks {
            earlier.snapshot = later.snapshot.clone();
            true
        } else {
            false
        }
    });
    // A cut can change the primary clip's crop/position/opacity even when no
    // new drawing snapshot exists at that time. Split the raster stream there.
    let boundaries: Vec<_> = project.tracks.iter().filter(|track| track.kind == TrackKind::Screen)
        .flat_map(|track| &track.clips)
        .flat_map(|clip| [clip.timeline_start_ticks, clip.timeline_start_ticks.saturating_add(clip.duration_ticks)])
        .filter(|at| *at < project.duration_ticks).collect();
    let mut additional = Vec::new();
    for at in boundaries {
        if scenes.iter().any(|scene| scene.at_ticks == at) { continue; }
        let snapshot = scenes.iter().rev().find(|scene| scene.at_ticks <= at).and_then(|scene| scene.snapshot.clone());
        additional.push(TimedScene { at_ticks: at, snapshot });
    }
    scenes.extend(additional);
    scenes.sort_by_key(|scene| scene.at_ticks);
    scenes.dedup_by_key(|scene| scene.at_ticks);
    if !scenes.iter().any(|scene| {
        scene
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| !snapshot.strokes.is_empty())
    }) {
        return Ok(None);
    }

    std::fs::create_dir_all(directory)?;
    let mut concat = String::from("ffconcat version 1.0\n");
    let timebase = f64::from(project.timebase.ticks_per_second.max(1));
    let mut last_file = String::new();
    let segment_count = scenes
        .windows(2)
        .filter(|pair| pair[1].at_ticks > pair[0].at_ticks)
        .count()
        .max(1) as u64;
    let mut completed = 0u64;
    for (index, pair) in scenes.windows(2).enumerate() {
        let duration_ticks = pair[1].at_ticks.saturating_sub(pair[0].at_ticks);
        if duration_ticks == 0 {
            continue;
        }
        if cancel.load(Ordering::Acquire) {
            anyhow::bail!("export canceled");
        }
        progress_milli.store(
            10 + completed.saturating_mul(90) / segment_count,
            Ordering::Release,
        );
        let name = format!("annotation-{index:06}.png");
        render_scene_png(
            pair[0].snapshot.as_ref(),
            width,
            height,
            project.tracks.iter().filter(|track| track.kind == TrackKind::Screen).flat_map(|track| &track.clips)
                .find(|clip| pair[0].at_ticks >= clip.timeline_start_ticks
                    && pair[0].at_ticks < clip.timeline_start_ticks.saturating_add(clip.duration_ticks))
                .map(|clip| clip.visual).unwrap_or_default(),
            &directory.join(&name),
        )?;
        writeln!(concat, "file '{name}'")?;
        writeln!(concat, "duration {:.6}", duration_ticks as f64 / timebase)?;
        last_file = name;
        completed += 1;
    }
    if last_file.is_empty() {
        return Ok(None);
    }
    writeln!(concat, "file '{last_file}'")?;
    let concat_path = directory.join("annotations.ffconcat");
    std::fs::write(&concat_path, concat)?;
    Ok(Some(concat_path))
}

fn append_clip_scenes(
    scenes: &mut Vec<TimedScene>,
    clip: &kelios_project::TimelineClip,
    document: &AnnotationDocument,
) {
    let source_end = clip
        .source_start_ticks
        .saturating_add(clip.source_duration_ticks());
    let initial = document.snapshot_at(clip.source_start_ticks).cloned();
    scenes.push(TimedScene {
        at_ticks: clip.timeline_start_ticks,
        snapshot: initial,
    });
    for snapshot in document.snapshots.iter().filter(|snapshot| {
        snapshot.at_ticks > clip.source_start_ticks && snapshot.at_ticks < source_end
    }) {
        scenes.push(TimedScene {
            at_ticks: clip.timeline_start_ticks.saturating_add(
                clip.timeline_offset_at(snapshot.at_ticks - clip.source_start_ticks),
            ),
            snapshot: Some(snapshot.clone()),
        });
    }
    scenes.push(TimedScene {
        at_ticks: clip
            .timeline_start_ticks
            .saturating_add(clip.duration_ticks),
        snapshot: None,
    });
}

fn render_scene_png(
    snapshot: Option<&AnnotationSnapshot>,
    width: u32,
    height: u32,
    visual: kelios_project::VisualAdjustment,
    destination: &std::path::Path,
) -> Result<()> {
    let mut pixmap = Pixmap::new(width, height).context("annotation canvas is too large")?;
    if let Some(snapshot) = snapshot {
        for stroke in &snapshot.strokes {
            render_stroke(&mut pixmap, snapshot, stroke);
        }
    }
    // CSS clip-path removes pixels without changing the layer's dimensions.
    // Apply that same operation before the centered scale/translation.
    let left = u64::from(width) * u64::from(visual.crop_left) / 10_000;
    let right = u64::from(width) * u64::from(10_000 - visual.crop_right) / 10_000;
    let top = u64::from(height) * u64::from(visual.crop_top) / 10_000;
    let bottom = u64::from(height) * u64::from(10_000 - visual.crop_bottom) / 10_000;
    for (index, pixel) in pixmap.data_mut().chunks_exact_mut(4).enumerate() {
        let x = index as u64 % u64::from(width); let y = index as u64 / u64::from(width);
        if x < left || x >= right || y < top || y >= bottom { pixel.fill(0); }
    }
    let scale = f32::from(visual.scale_milli) / 1000.0;
    let x = width as f32 * ((1.0-scale) * 0.5 + visual.position_x_milli as f32 / 1000.0);
    let y = height as f32 * ((1.0-scale) * 0.5 + visual.position_y_milli as f32 / 1000.0);
    let mut output = Pixmap::new(width, height).context("annotation canvas is too large")?;
    output.draw_pixmap(0, 0, pixmap.as_ref(), &PixmapPaint {
        opacity: f32::from(visual.opacity_milli) / 1000.0, ..Default::default()
    }, Transform::from_row(scale, 0.0, 0.0, scale, x, y), None);
    output
        .save_png(destination)
        .with_context(|| format!("could not render {}", destination.display()))
}

#[cfg(test)]
mod transform_tests {
    use super::*;

    #[test]
    fn rasterized_drawing_matches_crop_position_scale_and_opacity() {
        let directory = std::env::temp_dir().join(format!("kelios-drawing-transform-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&directory).unwrap();
        let snapshot = AnnotationSnapshot { at_ticks: 0, view_box: Default::default(), strokes: vec![AnnotationStroke {
            id: 1, tool: AnnotationTool::Line, color: [255,0,0,255], width_milli: 30,
            points: vec![kelios_project::AnnotationPoint { x: 1000, y: 5000 }, kelios_project::AnnotationPoint { x: 9000, y: 5000 }],
        }] };
        let path = directory.join("drawing.png");
        let visual = kelios_project::VisualAdjustment { crop_left: 5000, position_y_milli: 200, scale_milli: 500,
            opacity_milli: 500, ..Default::default() };
        render_scene_png(Some(&snapshot), 320, 180, visual, &path).unwrap();
        let pixmap = Pixmap::load_png(&path).unwrap();
        let alpha = |x: usize, y: usize| pixmap.data()[(y * 320 + x) * 4 + 3];
        assert!(alpha(190, 126) > 100 && alpha(190, 126) < 150, "Position/opacity must apply");
        assert_eq!(alpha(130, 126), 0, "Crop must remove the left half before centered scaling");
        assert_eq!(alpha(190, 90), 0, "Old drawing position must not remain visible");
        assert_eq!(alpha(240, 126), 0, "Drawing must respect the reduced scale");
        std::fs::remove_dir_all(directory).unwrap();
    }
}

fn render_stroke(pixmap: &mut Pixmap, snapshot: &AnnotationSnapshot, stroke: &AnnotationStroke) {
    let points = stroke
        .points
        .iter()
        .map(|point| map_point(snapshot, pixmap.width(), pixmap.height(), point.x, point.y))
        .collect::<Vec<_>>();
    if points.is_empty() {
        return;
    }
    let mut paint = Paint::default();
    paint.set_color_rgba8(
        stroke.color[0],
        stroke.color[1],
        stroke.color[2],
        stroke.color[3],
    );
    paint.anti_alias = true;
    let crop_scale = ANNOTATION_COORDINATE_MAX as f32 / f32::from(snapshot.view_box.width.max(1));
    let stroke_width = (f32::from(stroke.width_milli) * pixmap.width().min(pixmap.height()) as f32
        / 1_000.0
        * crop_scale)
        .clamp(1.0, 160.0);
    let path = stroke_path(stroke.tool, &points, stroke_width);
    if let Some(path) = path {
        pixmap.stroke_path(
            &path,
            &paint,
            &Stroke {
                width: stroke_width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    } else if let Some(dot) = PathBuilder::from_circle(points[0].0, points[0].1, stroke_width * 0.5)
    {
        pixmap.fill_path(
            &dot,
            &paint,
            tiny_skia::FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn map_point(snapshot: &AnnotationSnapshot, width: u32, height: u32, x: u16, y: u16) -> (f32, f32) {
    let view = snapshot.view_box;
    (
        (f32::from(x) - f32::from(view.x)) * width as f32 / f32::from(view.width.max(1)),
        (f32::from(y) - f32::from(view.y)) * height as f32 / f32::from(view.height.max(1)),
    )
}

fn stroke_path(tool: AnnotationTool, points: &[(f32, f32)], width: f32) -> Option<Path> {
    if points.len() == 1 {
        return None;
    }
    let (first, last) = (points[0], *points.last()?);
    let mut path = PathBuilder::new();
    match tool {
        AnnotationTool::Pen | AnnotationTool::Highlighter => {
            path.move_to(first.0, first.1);
            for point in &points[1..] {
                path.line_to(point.0, point.1);
            }
        }
        AnnotationTool::Line => line(&mut path, first, last),
        AnnotationTool::Arrow => {
            line(&mut path, first, last);
            let angle = (last.1 - first.1).atan2(last.0 - first.0);
            let wing = ((last.0 - first.0).hypot(last.1 - first.1) * 0.22)
                .clamp(width * 3.0, width * 10.0);
            for offset in [2.55f32, -2.55] {
                line(
                    &mut path,
                    last,
                    (
                        last.0 + (angle + offset).cos() * wing,
                        last.1 + (angle + offset).sin() * wing,
                    ),
                );
            }
        }
        AnnotationTool::Rectangle => {
            path.move_to(first.0, first.1);
            path.line_to(last.0, first.1);
            path.line_to(last.0, last.1);
            path.line_to(first.0, last.1);
            path.close();
        }
        AnnotationTool::Ellipse => {
            let center = ((first.0 + last.0) * 0.5, (first.1 + last.1) * 0.5);
            let radius = (
                (last.0 - first.0).abs() * 0.5,
                (last.1 - first.1).abs() * 0.5,
            );
            path.move_to(center.0 + radius.0, center.1);
            for step in 1..=64 {
                let angle = std::f32::consts::TAU * step as f32 / 64.0;
                path.line_to(
                    center.0 + radius.0 * angle.cos(),
                    center.1 + radius.1 * angle.sin(),
                );
            }
            path.close();
        }
    }
    path.finish()
}

fn line(path: &mut PathBuilder, from: (f32, f32), to: (f32, f32)) {
    path.move_to(from.0, from.1);
    path.line_to(to.0, to.1);
}
