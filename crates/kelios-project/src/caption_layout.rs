/// Caption geometry in final-canvas pixels. Using the shorter side keeps
/// portrait captions readable without inheriting the source video's crop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaptionLayout {
    pub font_size: f64,
    pub horizontal_margin: f64,
    pub bottom_margin: f64,
}

pub fn caption_layout(width: f64, height: f64) -> CaptionLayout {
    CaptionLayout {
        font_size: width.min(height) * 0.05,
        horizontal_margin: width * 0.07,
        bottom_margin: height * 0.05,
    }
}
