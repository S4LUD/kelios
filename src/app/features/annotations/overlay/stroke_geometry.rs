use super::*;

pub(super) fn erase_nearest(strokes: &mut Vec<AnnotationStroke>, point: AnnotationPoint) {
    let nearest = strokes
        .iter()
        .enumerate()
        .map(|(index, stroke)| (index, stroke_distance(stroke, point)))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((index, distance)) = nearest.filter(|(_, distance)| *distance <= 240.0) {
        let _ = distance;
        strokes.remove(index);
    }
}

fn stroke_distance(stroke: &AnnotationStroke, point: AnnotationPoint) -> f64 {
    let Some(first) = stroke.points.first().copied() else {
        return f64::INFINITY;
    };
    let end = stroke.points.last().copied().unwrap_or(first);
    match stroke.tool {
        AnnotationTool::Rectangle => {
            let corners = [
                first,
                AnnotationPoint {
                    x: end.x,
                    y: first.y,
                },
                end,
                AnnotationPoint {
                    x: first.x,
                    y: end.y,
                },
                first,
            ];
            corners
                .windows(2)
                .map(|pair| distance_to_segment(point, pair[0], pair[1]))
                .fold(f64::INFINITY, f64::min)
        }
        AnnotationTool::Ellipse => {
            let center = (
                (f64::from(first.x) + f64::from(end.x)) * 0.5,
                (f64::from(first.y) + f64::from(end.y)) * 0.5,
            );
            let radii = (
                f64::from(first.x.abs_diff(end.x)) * 0.5,
                f64::from(first.y.abs_diff(end.y)) * 0.5,
            );
            let mut previous = AnnotationPoint {
                x: (center.0 + radii.0).clamp(0.0, 10_000.0) as u16,
                y: center.1.clamp(0.0, 10_000.0) as u16,
            };
            let mut distance = f64::INFINITY;
            for step in 1..=32 {
                let angle = std::f64::consts::TAU * f64::from(step) / 32.0;
                let next = AnnotationPoint {
                    x: (center.0 + radii.0 * angle.cos()).clamp(0.0, 10_000.0) as u16,
                    y: (center.1 + radii.1 * angle.sin()).clamp(0.0, 10_000.0) as u16,
                };
                distance = distance.min(distance_to_segment(point, previous, next));
                previous = next;
            }
            distance
        }
        _ => stroke
            .points
            .windows(2)
            .map(|pair| distance_to_segment(point, pair[0], pair[1]))
            .reduce(f64::min)
            .unwrap_or_else(|| point_distance(first, point)),
    }
}

fn distance_to_segment(
    point: AnnotationPoint,
    start: AnnotationPoint,
    end: AnnotationPoint,
) -> f64 {
    let (px, py) = (f64::from(point.x), f64::from(point.y));
    let (ax, ay) = (f64::from(start.x), f64::from(start.y));
    let (bx, by) = (f64::from(end.x), f64::from(end.y));
    let (dx, dy) = (bx - ax, by - ay);
    let length_squared = dx * dx + dy * dy;
    if length_squared <= f64::EPSILON {
        return (px - ax).hypot(py - ay);
    }
    let t = (((px - ax) * dx + (py - ay) * dy) / length_squared).clamp(0.0, 1.0);
    (px - (ax + dx * t)).hypot(py - (ay + dy * t))
}

pub(super) fn point_distance(a: AnnotationPoint, b: AnnotationPoint) -> f64 {
    (f64::from(a.x) - f64::from(b.x)).hypot(f64::from(a.y) - f64::from(b.y))
}

pub(crate) fn css_color(color: [u8; 4]) -> String {
    format!(
        "rgba({}, {}, {}, {:.3})",
        color[0],
        color[1],
        color[2],
        f64::from(color[3]) / 255.0
    )
}

pub(crate) fn stroke_path(stroke: &AnnotationStroke) -> String {
    let Some(first) = stroke.points.first() else {
        return String::new();
    };
    let end = stroke.points.last().unwrap_or(first);
    match stroke.tool {
        AnnotationTool::Pen | AnnotationTool::Highlighter => stroke
            .points
            .iter()
            .enumerate()
            .map(|(index, point)| {
                format!(
                    "{}{} {}",
                    if index == 0 { "M" } else { "L" },
                    point.x,
                    point.y
                )
            })
            .collect::<Vec<_>>()
            .join(" "),
        AnnotationTool::Line => format!("M{} {} L{} {}", first.x, first.y, end.x, end.y),
        AnnotationTool::Rectangle => format!(
            "M{} {} H{} V{} H{} Z",
            first.x, first.y, end.x, end.y, first.x
        ),
        AnnotationTool::Ellipse => {
            let rx = first.x.abs_diff(end.x) / 2;
            let ry = first.y.abs_diff(end.y) / 2;
            let cx = (u32::from(first.x) + u32::from(end.x)) / 2;
            let cy = (u32::from(first.y) + u32::from(end.y)) / 2;
            format!(
                "M{} {} a{} {} 0 1 0 -{} 0 a{} {} 0 1 0 {} 0",
                cx + u32::from(rx),
                cy,
                rx,
                ry,
                u32::from(rx) * 2,
                rx,
                ry,
                u32::from(rx) * 2
            )
        }
        AnnotationTool::Arrow => {
            let angle = (f64::from(end.y) - f64::from(first.y))
                .atan2(f64::from(end.x) - f64::from(first.x));
            let length = point_distance(*first, *end)
                .mul_add(0.22, 0.0)
                .clamp(180.0, 520.0);
            let wing = |offset: f64| {
                (
                    f64::from(end.x) + (angle + offset).cos() * length,
                    f64::from(end.y) + (angle + offset).sin() * length,
                )
            };
            let a = wing(2.55);
            let b = wing(-2.55);
            format!(
                "M{} {} L{} {} M{} {} L{:.0} {:.0} M{} {} L{:.0} {:.0}",
                first.x, first.y, end.x, end.y, end.x, end.y, a.0, a.1, end.x, end.y, b.0, b.1
            )
        }
    }
}
