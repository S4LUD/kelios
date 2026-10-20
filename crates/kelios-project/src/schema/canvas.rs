use super::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CanvasFit {
    #[default]
    Fit,
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CanvasFraming {
    pub fit: CanvasFit,
    pub x_percent: u8,
    pub y_percent: u8,
}

impl Default for CanvasFraming {
    fn default() -> Self { Self {fit:CanvasFit::Fit,x_percent:50,y_percent:50} }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasPlacement {
    pub width: f64,
    pub height: f64,
    pub left: f64,
    pub top: f64,
}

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
    ImagePattern,
}

/// An immutable project image, repeated behind the video (never a timeline clip).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CanvasPattern {
    pub asset_id: String,
    /// Logo side as a percentage of the shorter canvas side (5..=30).
    pub size_percent: u8,
    /// Transparent gap as a percentage of the logo side (0..=100).
    pub spacing_percent: u8,
}

impl CanvasPattern {
    pub fn new(asset_id: String) -> Self {
        Self { asset_id, size_percent: 12, spacing_percent: 50 }
    }

    pub fn tile_geometry(&self, width: u32, height: u32) -> (u32, u32) {
        let logo = (width.min(height).saturating_mul(u32::from(self.size_percent)) / 100).max(2);
        let gap = logo * u32::from(self.spacing_percent) / 100;
        (logo, logo + gap)
    }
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
    #[serde(default,skip_serializing_if="ReelsLayout::is_standard")]
    pub reels: ReelsLayout,
    pub aspect: OutputAspect,
    /// Opaque sRGB value in 0xRRGGBB form.
    pub background_rgb: u32,
    /// Padding on every edge as a percentage of the shorter canvas side.
    pub padding_percent: u8,
    #[serde(default)]
    pub ambient: CanvasAmbient,
    #[serde(default)]
    pub framing: CanvasFraming,
}

impl Default for OutputCanvas {
    fn default() -> Self {
        Self {
            reels: ReelsLayout::Standard,
            aspect: OutputAspect::Source,
            background_rgb: 0x080910,
            padding_percent: 0,
            ambient: CanvasAmbient::default(),
            framing: CanvasFraming::default(),
        }
    }
}

impl OutputCanvas {
    /// Frame the composed source without stretching it. Fill clips the excess
    /// at the viewport; position chooses the visible portion, not a source trim.
    pub fn placement(self, source: (f64,f64), canvas: (f64,f64)) -> CanvasPlacement {
        let settings=self.effective();
        if settings!=self {return settings.placement(source,canvas);}
        let (sw,sh)=(source.0.max(0.000_001),source.1.max(0.000_001));
        let padding=canvas.0.min(canvas.1)*f64::from(self.padding_percent)/100.0;
        let (width,height)=((canvas.0-2.0*padding).max(1.0),(canvas.1-2.0*padding).max(1.0));
        let scale=match self.framing.fit {
            CanvasFit::Fit=>(width/sw).min(height/sh),
            CanvasFit::Fill=>(width/sw).max(height/sh),
        };
        let (x,y)=if self.framing.fit==CanvasFit::Fill {
            (f64::from(self.framing.x_percent)/100.0,f64::from(self.framing.y_percent)/100.0)
        } else {(0.5,0.5)};
        CanvasPlacement {width:sw*scale,height:sh*scale,left:padding+(width-sw*scale)*x,top:padding+(height-sh*scale)*y}
    }

    pub fn dimensions(self, source_width: u32, source_height: u32) -> (u32, u32) {
        let settings=self.effective();
        if settings!=self {return settings.dimensions(source_width,source_height);}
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
        let settings=self.effective();
        if settings!=self {return settings.content_bounds(canvas_width,canvas_height);}
        let inset = canvas_width.min(canvas_height) * u32::from(self.padding_percent) / 100;
        (
            canvas_width.saturating_sub(inset * 2).max(2) & !1,
            canvas_height.saturating_sub(inset * 2).max(2) & !1,
        )
    }
}
