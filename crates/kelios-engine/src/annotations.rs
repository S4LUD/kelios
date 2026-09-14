use super::*;
use kelios_project::{
    ANNOTATION_COORDINATE_MAX, AnnotationDocument, AnnotationPoint, AnnotationScene,
    AnnotationSnapshot, AnnotationStroke, AnnotationTool, AnnotationViewBox,
};
use std::sync::RwLock;

pub type SharedAnnotationScene = Arc<RwLock<AnnotationScene>>;
pub type SharedAnnotationViewBox = Arc<Mutex<AnnotationViewBox>>;

#[derive(Clone)]
pub(super) struct AnnotationRuntime {
    pub scene: SharedAnnotationScene,
    pub snapshots: Arc<Mutex<Vec<AnnotationSnapshot>>>,
    pub view_box: SharedAnnotationViewBox,
}

impl AnnotationRuntime {
    pub fn new() -> Self {
        Self {
            scene: Arc::new(RwLock::new(AnnotationScene::default())),
            snapshots: Arc::new(Mutex::new(Vec::new())),
            view_box: Arc::new(Mutex::new(AnnotationViewBox::default())),
        }
    }

    pub fn replace(&self, scene: AnnotationScene, at_ticks: Option<u64>) -> Result<()> {
        scene.validate().map_err(anyhow::Error::msg)?;
        {
            let mut current = self
                .scene
                .write()
                .unwrap_or_else(|value| value.into_inner());
            if scene.revision <= current.revision {
                return Ok(());
            }
            *current = scene.clone();
        }
        if let Some(at_ticks) = at_ticks {
            let mut snapshots = self
                .snapshots
                .lock()
                .unwrap_or_else(|value| value.into_inner());
            if snapshots
                .last()
                .is_some_and(|last| last.strokes == scene.strokes)
            {
                return Ok(());
            }
            snapshots.push(AnnotationSnapshot {
                at_ticks,
                strokes: scene.strokes,
                view_box: *self
                    .view_box
                    .lock()
                    .unwrap_or_else(|value| value.into_inner()),
            });
        }
        Ok(())
    }

    pub fn document(&self) -> AnnotationDocument {
        AnnotationDocument {
            version: 1,
            snapshots: self
                .snapshots
                .lock()
                .unwrap_or_else(|value| value.into_inner())
                .clone(),
        }
    }
}

pub(super) fn update_annotation_view_box(
    destination: &SharedAnnotationViewBox,
    source: (u32, u32),
    crop: kelios_focus::CropRect,
) {
    let normalized = |value: f32, extent: u32| {
        (value.max(0.0) * f32::from(ANNOTATION_COORDINATE_MAX) / extent.max(1) as f32)
            .round()
            .clamp(0.0, f32::from(ANNOTATION_COORDINATE_MAX)) as u16
    };
    let x = normalized(crop.x, source.0);
    let y = normalized(crop.y, source.1);
    let width = normalized(crop.w, source.0)
        .max(1)
        .min(ANNOTATION_COORDINATE_MAX - x);
    let height = normalized(crop.h, source.1)
        .max(1)
        .min(ANNOTATION_COORDINATE_MAX - y);
    *destination
        .lock()
        .unwrap_or_else(|value| value.into_inner()) = AnnotationViewBox {
        x,
        y,
        width,
        height,
    };
}

pub(super) fn overlay_annotations(
    frame: &mut [u8],
    width: u32,
    height: u32,
    crop: kelios_focus::CropRect,
    scene: &SharedAnnotationScene,
) {
    let Ok(scene) = scene.read() else {
        return;
    };
    if width == 0
        || height == 0
        || scene.strokes.is_empty()
        || frame.len() != width as usize * height as usize * 4
    {
        return;
    }
    for stroke in &scene.strokes {
        draw_stroke(frame, width, height, crop, stroke);
    }
}

fn output_point(
    point: AnnotationPoint,
    width: u32,
    height: u32,
    crop: kelios_focus::CropRect,
) -> (f32, f32) {
    let max = f32::from(ANNOTATION_COORDINATE_MAX);
    let source = kelios_focus::Vec2::new(
        f32::from(point.x) * width as f32 / max,
        f32::from(point.y) * height as f32 / max,
    );
    let mapped = cursor_output_pos(width as f32, height as f32, crop, source);
    (mapped.x, mapped.y)
}

fn draw_stroke(
    frame: &mut [u8],
    width: u32,
    height: u32,
    crop: kelios_focus::CropRect,
    stroke: &AnnotationStroke,
) {
    let points = stroke
        .points
        .iter()
        .map(|point| output_point(*point, width, height, crop))
        .collect::<Vec<_>>();
    if points.is_empty() {
        return;
    }
    let scale = width as f32 / crop.w.max(1.0);
    let radius =
        ((stroke.width_milli as f32 * width.min(height) as f32 / 2_000.0) * scale).clamp(1.0, 80.0);
    match stroke.tool {
        AnnotationTool::Pen => {
            if points.len() == 1 {
                draw_disk(frame, width, height, points[0], radius, stroke.color);
            }
            for pair in points.windows(2) {
                draw_segment(frame, width, height, pair[0], pair[1], radius, stroke.color);
            }
        }
        AnnotationTool::Highlighter => {
            draw_highlighter(frame, width, height, &points, radius, stroke.color)
        }
        AnnotationTool::Line => draw_segment(
            frame,
            width,
            height,
            points[0],
            *points.last().unwrap_or(&points[0]),
            radius,
            stroke.color,
        ),
        AnnotationTool::Arrow => draw_arrow(frame, width, height, &points, radius, stroke.color),
        AnnotationTool::Rectangle => {
            let (a, b) = (points[0], *points.last().unwrap_or(&points[0]));
            let corners = [(a.0, a.1), (b.0, a.1), b, (a.0, b.1), (a.0, a.1)];
            for pair in corners.windows(2) {
                draw_segment(frame, width, height, pair[0], pair[1], radius, stroke.color);
            }
        }
        AnnotationTool::Ellipse => {
            draw_ellipse(frame, width, height, &points, radius, stroke.color)
        }
    }
}

fn draw_highlighter(
    frame: &mut [u8],
    width: u32,
    height: u32,
    points: &[(f32, f32)],
    radius: f32,
    color: [u8; 4],
) {
    let min_x = points
        .iter()
        .map(|point| point.0)
        .fold(f32::INFINITY, f32::min);
    let max_x = points
        .iter()
        .map(|point| point.0)
        .fold(f32::NEG_INFINITY, f32::max);
    let min_y = points
        .iter()
        .map(|point| point.1)
        .fold(f32::INFINITY, f32::min);
    let max_y = points
        .iter()
        .map(|point| point.1)
        .fold(f32::NEG_INFINITY, f32::max);
    let left = (min_x - radius).floor().max(0.0) as u32;
    let right = (max_x + radius).ceil().min(width.saturating_sub(1) as f32) as u32;
    let top = (min_y - radius).floor().max(0.0) as u32;
    let bottom = (max_y + radius).ceil().min(height.saturating_sub(1) as f32) as u32;
    if left > right || top > bottom {
        return;
    }
    let mask_width = right - left + 1;
    let mask_height = bottom - top + 1;
    let mut coverage = vec![0u8; mask_width as usize * mask_height as usize];
    if points.len() == 1 {
        mask_disk(&mut coverage, (left, top, right, bottom), points[0], radius);
    }
    for pair in points.windows(2) {
        mask_segment(
            &mut coverage,
            (left, top, right, bottom),
            pair[0],
            pair[1],
            radius,
        );
    }
    for (index, alpha) in coverage
        .into_iter()
        .enumerate()
        .filter(|(_, value)| *value > 0)
    {
        let x = left + index as u32 % mask_width;
        let y = top + index as u32 / mask_width;
        blend_bgra(frame, width, x, y, color, f32::from(alpha) / 255.0);
    }
}

fn mask_segment(
    coverage: &mut [u8],
    bounds: (u32, u32, u32, u32),
    from: (f32, f32),
    to: (f32, f32),
    radius: f32,
) {
    let distance = (to.0 - from.0).hypot(to.1 - from.1);
    let steps = (distance / radius.max(1.0)).ceil().max(1.0) as u32;
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        mask_disk(
            coverage,
            bounds,
            (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t),
            radius,
        );
    }
}

fn mask_disk(coverage: &mut [u8], bounds: (u32, u32, u32, u32), center: (f32, f32), radius: f32) {
    let (mask_left, mask_top, mask_right, mask_bottom) = bounds;
    let mask_width = mask_right - mask_left + 1;
    let left = (center.0 - radius).floor().max(mask_left as f32) as u32;
    let right = (center.0 + radius).ceil().min(mask_right as f32) as u32;
    let top = (center.1 - radius).floor().max(mask_top as f32) as u32;
    let bottom = (center.1 + radius).ceil().min(mask_bottom as f32) as u32;
    for y in top..=bottom {
        for x in left..=right {
            let distance = (x as f32 + 0.5 - center.0).hypot(y as f32 + 0.5 - center.1);
            // A partially covered translucent edge reads as a second, darker
            // outline. Highlighter strokes intentionally use a binary mask so
            // their opacity is uniform all the way to the boundary.
            let alpha = if distance <= radius { 255 } else { 0 };
            let index = (y - mask_top) * mask_width + (x - mask_left);
            let value = &mut coverage[index as usize];
            *value = (*value).max(alpha);
        }
    }
}

fn draw_arrow(
    frame: &mut [u8],
    width: u32,
    height: u32,
    points: &[(f32, f32)],
    radius: f32,
    color: [u8; 4],
) {
    let (start, end) = (points[0], *points.last().unwrap_or(&points[0]));
    draw_segment(frame, width, height, start, end, radius, color);
    let angle = (end.1 - start.1).atan2(end.0 - start.0);
    let wing = ((end.0 - start.0).hypot(end.1 - start.1) * 0.22).clamp(12.0, 42.0);
    for offset in [2.55f32, -2.55] {
        let tip = (
            end.0 + (angle + offset).cos() * wing,
            end.1 + (angle + offset).sin() * wing,
        );
        draw_segment(frame, width, height, end, tip, radius, color);
    }
}

fn draw_ellipse(
    frame: &mut [u8],
    width: u32,
    height: u32,
    points: &[(f32, f32)],
    radius: f32,
    color: [u8; 4],
) {
    let (a, b) = (points[0], *points.last().unwrap_or(&points[0]));
    let center = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
    let radii = ((b.0 - a.0).abs() * 0.5, (b.1 - a.1).abs() * 0.5);
    let mut previous = (center.0 + radii.0, center.1);
    for step in 1..=48 {
        let angle = std::f32::consts::TAU * step as f32 / 48.0;
        let next = (
            center.0 + radii.0 * angle.cos(),
            center.1 + radii.1 * angle.sin(),
        );
        draw_segment(frame, width, height, previous, next, radius, color);
        previous = next;
    }
}

fn draw_segment(
    frame: &mut [u8],
    width: u32,
    height: u32,
    from: (f32, f32),
    to: (f32, f32),
    radius: f32,
    color: [u8; 4],
) {
    let distance = (to.0 - from.0).hypot(to.1 - from.1);
    let steps = (distance / radius.max(1.0)).ceil().max(1.0) as u32;
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        draw_disk(
            frame,
            width,
            height,
            (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t),
            radius,
            color,
        );
    }
}

fn draw_disk(
    frame: &mut [u8],
    width: u32,
    height: u32,
    center: (f32, f32),
    radius: f32,
    color: [u8; 4],
) {
    let left = (center.0 - radius).floor().max(0.0) as u32;
    let right = (center.0 + radius)
        .ceil()
        .min(width.saturating_sub(1) as f32) as u32;
    let top = (center.1 - radius).floor().max(0.0) as u32;
    let bottom = (center.1 + radius)
        .ceil()
        .min(height.saturating_sub(1) as f32) as u32;
    for y in top..=bottom {
        for x in left..=right {
            let distance = (x as f32 + 0.5 - center.0).hypot(y as f32 + 0.5 - center.1);
            let coverage = (radius + 0.75 - distance).clamp(0.0, 1.0);
            if coverage > 0.0 {
                blend_bgra(frame, width, x, y, color, coverage);
            }
        }
    }
}

fn blend_bgra(frame: &mut [u8], width: u32, x: u32, y: u32, rgba: [u8; 4], coverage: f32) {
    let index = ((y * width + x) * 4) as usize;
    let alpha = f32::from(rgba[3]) / 255.0 * coverage;
    for (offset, source) in [(0, rgba[2]), (1, rgba[1]), (2, rgba[0])] {
        frame[index + offset] = (f32::from(frame[index + offset]) * (1.0 - alpha)
            + f32::from(source) * alpha)
            .round() as u8;
    }
    frame[index + 3] = 255;
}

pub(super) fn write_annotation_document(
    path: &std::path::Path,
    document: &AnnotationDocument,
) -> Result<()> {
    let temporary = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(document)?;
    let mut file = std::fs::File::create(&temporary)?;
    std::io::Write::write_all(&mut file, &bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(temporary, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annotation_line_changes_pixels() {
        let scene = Arc::new(RwLock::new(AnnotationScene {
            revision: 1,
            strokes: vec![AnnotationStroke {
                id: 1,
                tool: AnnotationTool::Line,
                color: [255, 0, 0, 255],
                width_milli: 8,
                points: vec![
                    AnnotationPoint { x: 1_000, y: 1_000 },
                    AnnotationPoint { x: 9_000, y: 9_000 },
                ],
            }],
        }));
        let mut frame = vec![0; 100 * 100 * 4];
        overlay_annotations(
            &mut frame,
            100,
            100,
            kelios_focus::CropRect {
                x: 0.0,
                y: 0.0,
                w: 100.0,
                h: 100.0,
            },
            &scene,
        );
        assert!(frame.iter().any(|value| *value != 0));
    }

    #[test]
    fn highlighter_does_not_compound_alpha_between_samples() {
        let mut frame = vec![0; 100 * 40 * 4];
        draw_highlighter(
            &mut frame,
            100,
            40,
            &[(10.0, 20.0), (90.0, 20.0)],
            5.0,
            [255, 220, 0, 92],
        );
        let pixel = |x: usize| {
            let index = (20 * 100 + x) * 4;
            [
                frame[index],
                frame[index + 1],
                frame[index + 2],
                frame[index + 3],
            ]
        };
        assert_eq!(pixel(10), pixel(50));
        assert_eq!(pixel(50), pixel(90));
    }
}
