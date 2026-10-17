use super::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputAspect {
    #[default]
    Source,
    Wide,
    Square,
    Portrait,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CanvasBackgroundMode {
    Color,
    VideoFill,
    BlurredVideo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanvasAmbient {
    pub mode: CanvasBackgroundMode,
    pub blur_percent: u8,
    pub dim_percent: u8,
}
impl Default for CanvasAmbient {
    fn default() -> Self {
        Self {
            mode: CanvasBackgroundMode::Color,
            blur_percent: 40,
            dim_percent: 25,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputCanvas {
    pub aspect: OutputAspect,
    /// Opaque sRGB value in 0xRRGGBB form.
    pub background_rgb: u32,
    /// Padding on every edge as a percentage of the shorter canvas side.
    pub padding_percent: u8,
    #[serde(default)]
    pub ambient: CanvasAmbient,
}

impl Default for OutputCanvas {
    fn default() -> Self {
        Self {
            aspect: OutputAspect::Source,
            background_rgb: 0x080910,
            padding_percent: 0,
            ambient: CanvasAmbient::default(),
        }
    }
}

impl OutputCanvas {
    pub fn dimensions(self, source_width: u32, source_height: u32) -> (u32, u32) {
        // Canvas changes add space around the selected export resolution; they
        // must not silently shrink the recording to make the new frame fit.
        let width = f64::from(source_width.max(2) & !1);
        let height = f64::from(source_height.max(2) & !1);
        let aspect = match self.aspect {
            OutputAspect::Source => width / height,
            OutputAspect::Wide => 16.0 / 9.0,
            OutputAspect::Square => 1.0,
            OutputAspect::Portrait => 9.0 / 16.0,
        };
        let unit_width = aspect.max(1.0);
        let unit_height = (1.0 / aspect).max(1.0);
        let padding = f64::from(self.padding_percent.min(20)) / 100.0 * 2.0;
        let short_side = (width / (unit_width - padding)).max(height / (unit_height - padding));
        let even_ceil =
            |value: f64| -> u32 { ((value / 2.0).ceil() as u32).saturating_mul(2).max(2) & !1 };
        // Round the shorter side first, so even-sized codec frames still contain
        // every source pixel after the integer padding calculation.
        let short_side = f64::from(even_ceil(short_side));
        (
            even_ceil(short_side * unit_width),
            even_ceil(short_side * unit_height),
        )
    }

    pub fn content_bounds(self, canvas_width: u32, canvas_height: u32) -> (u32, u32) {
        let inset = canvas_width.min(canvas_height) * u32::from(self.padding_percent) / 100;
        (
            canvas_width.saturating_sub(inset * 2).max(2) & !1,
            canvas_height.saturating_sub(inset * 2).max(2) & !1,
        )
    }
}
