use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualAdjustment {
    /// Crop inset in basis points of the source width or height.
    pub crop_left: u16,
    pub crop_top: u16,
    pub crop_right: u16,
    pub crop_bottom: u16,
    /// Position relative to the output canvas in thousandths of its size.
    pub position_x_milli: i32,
    pub position_y_milli: i32,
    /// Scale and opacity where 1000 represents 100%.
    pub scale_milli: u16,
    pub opacity_milli: u16,
    /// Clockwise rotation in thousandths of a degree.
    #[serde(default)]
    pub rotation_milli_degrees: i32,
    #[serde(default)]
    pub entrance_animation: ElementAnimation,
    #[serde(default)]
    pub exit_animation: ElementAnimation,
    #[serde(default)]
    pub animation_duration_ticks: u64,
    /// Non-destructive mask applied while compositing this visual clip.
    #[serde(default)]
    pub mask: VisualMask,
    /// Optional placement inside the uncropped output frame. This preserves
    /// the live camera bubble composition for separate-media projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composition: Option<CompositionRect>,
}

/// Only explicitly supplied fields are changed, preserving concurrent edits
/// from independent controls.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElementVisualPatch {
    pub position_x_milli: Option<i32>,
    pub position_y_milli: Option<i32>,
    pub scale_milli: Option<u16>,
    pub opacity_milli: Option<u16>,
    pub rotation_milli_degrees: Option<i32>,
    pub entrance_animation: Option<ElementAnimation>,
    pub exit_animation: Option<ElementAnimation>,
    pub animation_duration_ticks: Option<u64>,
}

impl ElementVisualPatch {
    pub fn between(previous: VisualAdjustment, next: VisualAdjustment) -> Self {
        Self {
            position_x_milli: (previous.position_x_milli != next.position_x_milli)
                .then_some(next.position_x_milli),
            position_y_milli: (previous.position_y_milli != next.position_y_milli)
                .then_some(next.position_y_milli),
            scale_milli: (previous.scale_milli != next.scale_milli).then_some(next.scale_milli),
            opacity_milli: (previous.opacity_milli != next.opacity_milli)
                .then_some(next.opacity_milli),
            rotation_milli_degrees: (previous.rotation_milli_degrees
                != next.rotation_milli_degrees)
                .then_some(next.rotation_milli_degrees),
            entrance_animation: (previous.entrance_animation != next.entrance_animation)
                .then_some(next.entrance_animation),
            exit_animation: (previous.exit_animation != next.exit_animation)
                .then_some(next.exit_animation),
            animation_duration_ticks: (previous.animation_duration_ticks
                != next.animation_duration_ticks)
                .then_some(next.animation_duration_ticks),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompositionRect {
    /// Rectangle coordinates in thousandths of the output width or height.
    pub x_milli: u16,
    pub y_milli: u16,
    pub width_milli: u16,
    pub height_milli: u16,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisualMask {
    #[default]
    None,
    Circle,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ElementAnimation {
    #[default]
    None,
    Fade,
    Scale,
    SlideUp,
}

impl Default for VisualAdjustment {
    fn default() -> Self {
        Self {
            crop_left: 0,
            crop_top: 0,
            crop_right: 0,
            crop_bottom: 0,
            position_x_milli: 0,
            position_y_milli: 0,
            scale_milli: 1_000,
            opacity_milli: 1_000,
            rotation_milli_degrees: 0,
            entrance_animation: ElementAnimation::None,
            exit_animation: ElementAnimation::None,
            animation_duration_ticks: 300_000,
            mask: VisualMask::None,
            composition: None,
        }
    }
}

/// Legacy camera clips have no recorded placement. Resolve a single stable
/// fallback in both renderers instead of showing it only in the preview.
pub fn default_camera_composition(mask: VisualMask, source_aspect: f64) -> CompositionRect {
    let aspect = if source_aspect.is_finite() && source_aspect > 0.0 {
        source_aspect
    } else {
        16.0 / 9.0
    };
    let (width, height) = if mask == VisualMask::Circle {
        if aspect >= 1.0 {
            (240.0 / aspect, 240.0)
        } else {
            (240.0, 240.0 * aspect)
        }
    } else {
        (240.0, 240.0)
    };
    let width_milli = width.round().clamp(1.0, 980.0) as u16;
    let height_milli = height.round().clamp(1.0, 980.0) as u16;
    CompositionRect {
        x_milli: 980 - width_milli,
        y_milli: 980 - height_milli,
        width_milli,
        height_milli,
    }
}
