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
        config.shape,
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
            shape: config.shape,
        },
        composition,
    )
}

pub(super) fn external_camera_layout(
    pip_width: u32,
    placement: CameraPlacement,
    shape: CameraShape,
    source: (u32, u32),
    bounds: kelios_capture::CaptureRect,
) -> (u32, u32, u32, CompositionRect) {
    let scale_x = f64::from(source.0) / f64::from(bounds.width.max(1));
    let scale_y = f64::from(source.1) / f64::from(bounds.height.max(1));
    let requested_width = (f64::from(pip_width) * scale_x).round() as u32;
    let (width, height) = camera_dimensions(requested_width, shape, source);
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

pub(super) fn camera_dimensions(
    requested_width: u32,
    shape: CameraShape,
    source: (u32, u32),
) -> (u32, u32) {
    let width_from_height = match shape {
        CameraShape::Circle => source.1,
        CameraShape::Rectangle => source.1.saturating_mul(16) / 9,
        CameraShape::Portrait => source.1.saturating_mul(9) / 16,
    };
    let max_width = (source.0.saturating_mul(2) / 5)
        .min(width_from_height)
        .max(1);
    let min_width = 64.min(max_width);
    let width = requested_width.clamp(min_width, max_width);
    let height = match shape {
        CameraShape::Circle => width,
        CameraShape::Rectangle => (width * 9 / 16).max(1),
        CameraShape::Portrait => (width * 16 / 9).max(1),
    };
    (width, height.min(source.1.max(1)))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portrait_camera_keeps_nine_by_sixteen_geometry() {
        assert_eq!(
            camera_dimensions(270, CameraShape::Portrait, (1920, 1080)),
            (270, 480)
        );
    }

    #[test]
    fn portrait_camera_scales_down_inside_a_small_capture() {
        assert_eq!(
            camera_dimensions(270, CameraShape::Portrait, (320, 180)),
            (101, 179)
        );
    }
}
