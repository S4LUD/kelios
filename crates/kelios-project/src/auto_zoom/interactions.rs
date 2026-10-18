use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InteractionKind {
    CursorMove,
    Click,
    TypingActivity,
    /// Native insertion-caret geometry; never contains typed text.
    CaretActivity,
    PointerDown,
    PointerUp,
    /// Recording-time Smart Zoom controls; coordinates are unused.
    SmartZoomEnabled,
    SmartZoomDisabled,
}

impl InteractionKind {
    pub fn smart_zoom_state(self) -> Option<bool> {
        match self {
            Self::SmartZoomEnabled => Some(true),
            Self::SmartZoomDisabled => Some(false),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorAppearance {
    #[default]
    Arrow,
    Hand,
    Grabbing,
    Pencil,
    IBeam,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InteractionEvent {
    pub at_ticks: u64,
    pub kind: InteractionKind,
    pub x: u16,
    pub y: u16,
    #[serde(default)]
    pub cursor: CursorAppearance,
}

/// Cursor samples closer than this are part of one continuous movement.
/// Longer gaps represent idle time and hold the previous position instead of
/// making the pointer drift toward the next activity.
pub const MAX_CURSOR_INTERPOLATION_TICKS: u64 = 100_000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InterpolatedCursor {
    pub x: f64,
    pub y: f64,
    pub cursor: CursorAppearance,
}

pub fn interpolated_cursor_at(
    interactions: &[InteractionEvent],
    at_ticks: u64,
) -> Option<InterpolatedCursor> {
    let insertion = interactions.partition_point(|event| event.at_ticks <= at_ticks);
    let left = interactions[..insertion]
        .iter()
        .rev()
        .find(|event| event.kind == InteractionKind::CursorMove)?;
    let right = interactions[insertion..]
        .iter()
        .find(|event| event.kind == InteractionKind::CursorMove);
    let progress = right
        .filter(|right| {
            right.at_ticks > left.at_ticks
                && right.at_ticks.saturating_sub(left.at_ticks) <= MAX_CURSOR_INTERPOLATION_TICKS
        })
        .map_or(0.0, |right| {
            normalized_progress(at_ticks, left.at_ticks, right.at_ticks)
        });
    let right = right.unwrap_or(left);
    Some(InterpolatedCursor {
        x: (f64::from(left.x) + (f64::from(right.x) - f64::from(left.x)) * progress) / 10_000.0,
        y: (f64::from(left.y) + (f64::from(right.y) - f64::from(left.y)) * progress) / 10_000.0,
        cursor: left.cursor,
    })
}
