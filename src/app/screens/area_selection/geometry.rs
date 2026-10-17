use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct SelectionRect {
    pub(super) left: f64,
    pub(super) top: f64,
    pub(super) width: f64,
    pub(super) height: f64,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum ResizeCorner {
    NorthWest,
    North,
    NorthEast,
    East,
    SouthWest,
    South,
    SouthEast,
    West,
}

pub(super) fn rect_from_points(
    start_x: f64,
    start_y: f64,
    end_x: f64,
    end_y: f64,
    viewport_width: f64,
    viewport_height: f64,
) -> SelectionRect {
    let start_x = start_x.clamp(0.0, viewport_width);
    let start_y = start_y.clamp(0.0, viewport_height);
    let end_x = end_x.clamp(0.0, viewport_width);
    let end_y = end_y.clamp(0.0, viewport_height);
    SelectionRect {
        left: start_x.min(end_x),
        top: start_y.min(end_y),
        width: (end_x - start_x).abs(),
        height: (end_y - start_y).abs(),
    }
}

pub(super) fn move_rect(
    origin: SelectionRect,
    delta_x: f64,
    delta_y: f64,
    viewport_width: f64,
    viewport_height: f64,
) -> SelectionRect {
    SelectionRect {
        left: (origin.left + delta_x).clamp(0.0, (viewport_width - origin.width).max(0.0)),
        top: (origin.top + delta_y).clamp(0.0, (viewport_height - origin.height).max(0.0)),
        ..origin
    }
}

pub(super) fn resize_rect(
    origin: SelectionRect,
    corner: ResizeCorner,
    pointer_x: f64,
    pointer_y: f64,
    viewport_width: f64,
    viewport_height: f64,
) -> SelectionRect {
    let left = origin.left;
    let top = origin.top;
    let right = origin.left + origin.width;
    let bottom = origin.top + origin.height;
    match corner {
        ResizeCorner::NorthWest => rect_from_points(
            right,
            bottom,
            pointer_x,
            pointer_y,
            viewport_width,
            viewport_height,
        ),
        ResizeCorner::NorthEast => rect_from_points(
            left,
            bottom,
            pointer_x,
            pointer_y,
            viewport_width,
            viewport_height,
        ),
        ResizeCorner::SouthWest => rect_from_points(
            right,
            top,
            pointer_x,
            pointer_y,
            viewport_width,
            viewport_height,
        ),
        ResizeCorner::SouthEast => rect_from_points(
            left,
            top,
            pointer_x,
            pointer_y,
            viewport_width,
            viewport_height,
        ),
        ResizeCorner::North => {
            let next_top = pointer_y.clamp(0.0, viewport_height);
            SelectionRect {
                top: next_top.min(bottom),
                height: (bottom - next_top).abs(),
                ..origin
            }
        }
        ResizeCorner::South => {
            let next_bottom = pointer_y.clamp(0.0, viewport_height);
            SelectionRect {
                top: top.min(next_bottom),
                height: (next_bottom - top).abs(),
                ..origin
            }
        }
        ResizeCorner::West => {
            let next_left = pointer_x.clamp(0.0, viewport_width);
            SelectionRect {
                left: next_left.min(right),
                width: (right - next_left).abs(),
                ..origin
            }
        }
        ResizeCorner::East => {
            let next_right = pointer_x.clamp(0.0, viewport_width);
            SelectionRect {
                left: left.min(next_right),
                width: (next_right - left).abs(),
                ..origin
            }
        }
    }
}

pub(super) fn selection_dimensions(rect: SelectionRect, request: &AreaPickerRequest) -> (u32, u32) {
    let (viewport_width, viewport_height) = viewport_size();
    let width =
        (rect.width * f64::from(request.display_width) / viewport_width.max(1.0)).round() as u32;
    let height =
        (rect.height * f64::from(request.display_height) / viewport_height.max(1.0)).round() as u32;
    (width, height)
}

pub(super) fn selection_actions_style(rect: SelectionRect) -> String {
    let (viewport_width, viewport_height) = viewport_size();
    let center = (rect.left + rect.width * 0.5).clamp(142.0, (viewport_width - 142.0).max(142.0));
    let below = rect.top + rect.height + 14.0;
    let top = if below + 54.0 <= viewport_height - 12.0 {
        below
    } else {
        (rect.top - 64.0).max(12.0)
    };
    format!("left:{center:.2}px;top:{top:.2}px")
}

pub(super) fn initial_selection_rect(request: &AreaPickerRequest) -> Option<SelectionRect> {
    let selection = request.initial_selection.as_ref()?;
    let (viewport_width, viewport_height) = viewport_size();
    let scale_x = viewport_width / f64::from(request.display_width.max(1));
    let scale_y = viewport_height / f64::from(request.display_height.max(1));
    Some(SelectionRect {
        left: f64::from(selection.x) * scale_x,
        top: f64::from(selection.y) * scale_y,
        width: f64::from(selection.width) * scale_x,
        height: f64::from(selection.height) * scale_y,
    })
}
