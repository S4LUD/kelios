use super::*;
use kelios_project::CompositionRect;

pub(super) fn external_camera_feed(
    config: &ExternalCameraConfig,
    source: (u32, u32),
    bounds: kelios_capture::CaptureRect,
) -> (CamFeed, CompositionRect) {
    let (x, y, width, composition) = external_camera_layout(
        config.pip_width,
        config.placement,
        config.circle,
        source,
        bounds,
    );
    (
        CamFeed {
            slot: config.slot.clone(),
            placement: CameraPlacement::Absolute {
                x: x as i32,
                y: y as i32,
            },
            pip_width: Some(width),
            circle: config.circle,
        },
        composition,
    )
}

pub(super) fn external_camera_layout(
    pip_width: u32,
    placement: CameraPlacement,
    circle: bool,
    source: (u32, u32),
    bounds: kelios_capture::CaptureRect,
) -> (u32, u32, u32, CompositionRect) {
    let scale_x = f64::from(source.0) / f64::from(bounds.width.max(1));
    let scale_y = f64::from(source.1) / f64::from(bounds.height.max(1));
    let width =
        ((f64::from(pip_width) * scale_x).round() as u32).clamp(64, (source.0 * 2 / 5).max(64));
    let height = if circle {
        width
    } else {
        (width * 9 / 16).max(36)
    }
    .min(source.1);
    let max_x = source.0.saturating_sub(width);
    let max_y = source.1.saturating_sub(height);
    let (x, y) = match placement {
        CameraPlacement::Absolute { x, y } => (
            ((f64::from(x) * scale_x).round() as i64).clamp(0, i64::from(max_x)) as u32,
            ((f64::from(y) * scale_y).round() as i64).clamp(0, i64::from(max_y)) as u32,
        ),
        CameraPlacement::Corner(corner) => corner_position(corner, source, (width, height)),
    };
    let normalized = |value: u32, extent: u32| {
        ((u64::from(value) * 1_000 + u64::from(extent) / 2) / u64::from(extent.max(1))).min(1_000)
            as u16
    };
    let x_milli = normalized(x, source.0);
    let y_milli = normalized(y, source.1);
    let width_milli = normalized(width, source.0).max(1).min(1_000 - x_milli);
    let height_milli = normalized(height, source.1).max(1).min(1_000 - y_milli);
    (
        x,
        y,
        width,
        CompositionRect {
            x_milli,
            y_milli,
            width_milli,
            height_milli,
        },
    )
}

fn corner_position(
    corner: kelios_focus::PipCorner,
    source: (u32, u32),
    camera: (u32, u32),
) -> (u32, u32) {
    let margin = 24u32;
    let right = source.0.saturating_sub(camera.0).saturating_sub(margin);
    let bottom = source.1.saturating_sub(camera.1).saturating_sub(margin);
    match corner {
        kelios_focus::PipCorner::TopLeft => (margin.min(right), margin.min(bottom)),
        kelios_focus::PipCorner::TopRight => (right, margin.min(bottom)),
        kelios_focus::PipCorner::BottomLeft => (margin.min(right), bottom),
        kelios_focus::PipCorner::BottomRight | kelios_focus::PipCorner::Auto => (right, bottom),
    }
}
