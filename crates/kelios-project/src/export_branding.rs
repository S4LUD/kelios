//! Trusted export artwork and proportional placement shared by preview/render.
//! Branding is a render policy, never a user-editable project asset.
pub const EXPORT_WATERMARK_SVG: &str = include_str!("../assets/export-watermark.svg");

/// Square artwork size and safe inset, relative to the final canvas short edge.
pub fn export_watermark_layout(width: f64, height: f64) -> (f64, f64) {
    let short = width.min(height).max(0.0);
    (short * 0.08, short * 0.02)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn branding_is_proportional_and_fits_all_canvas_orientations() {
        for (width, height) in [(1280.0,720.0),(720.0,1280.0),(720.0,720.0),(2.0,2.0)] {
            let (size,inset)=export_watermark_layout(width,height);
            assert!((size/width.min(height)-0.08).abs()<1e-9);
            assert!(size+2.0*inset<=width.min(height));
        }
        assert!(!EXPORT_WATERMARK_SVG.contains("prefers-color-scheme"));
        assert!(!EXPORT_WATERMARK_SVG.contains("currentColor"));
    }
}
