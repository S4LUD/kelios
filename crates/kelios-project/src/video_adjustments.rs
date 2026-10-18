use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoAdjustmentProperty {
    Exposure,
    Brightness,
    Contrast,
    Saturation,
    Vibrance,
    Warmth,
    Tint,
    Highlights,
    Shadows,
    Sharpness,
    Fade,
    Grain,
    Vignette,
}

#[cfg(test)]
mod grain_tests {
    use super::*;

    #[test]
    fn grain_is_stable_balanced_fine_and_bounded() {
        let settings = VideoAdjustments { grain: 100, ..Default::default() };
        let mut sum = 0_i64;
        let mut changed_neighbors = 0;
        let mut bins = [0_u32; 103];
        for y in 0..128 {
            for x in 0..128 {
                let (_, noise) = settings.spatial_factors(x,y,128,128);
                assert_eq!(noise,settings.spatial_factors(x,y,128,128).1);
                // Noise is per source pixel, not block-sized in a fixed grid.
                assert_eq!(noise,settings.spatial_factors(x,y,3840,2160).1);
                let delta = i16::from(noise)-128;
                assert!(delta.abs()<=51);
                bins[(delta+51) as usize]+=1;
                sum+=i64::from(delta);
                if x>0 && noise!=settings.spatial_factors(x-1,y,128,128).1 {changed_neighbors+=1;}
                assert_eq!(VideoAdjustments::default().spatial_factors(x,y,128,128).1,128);
            }
        }
        assert!((sum as f64 / 16384.0).abs()<0.5,"Grain must not bias brightness");
        assert!(changed_neighbors>13000,"Adjacent pixels must not form noise blocks");
        assert!(bins[51]>bins[6]*3,"Triangular noise favors subtle values over harsh speckles");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_controls_are_bounded_and_independent() {
        for (property, _) in VideoAdjustmentProperty::ALL {
            let mut settings = VideoAdjustments::default();
            settings.set(property, 50);
            assert!(settings.valid());
            for (other, _) in VideoAdjustmentProperty::ALL {
                assert_eq!(settings.get(other), if other == property { 50 } else { 0 });
            }
            settings.set(property, 101);
            assert!(!settings.valid());
            settings.set(property, property.minimum() - 1);
            assert!(!settings.valid());
        }
    }

    #[test]
    fn neutral_color_and_lut_are_identity_with_known_quantization() {
        let settings = VideoAdjustments::default();
        for rgb in [[0.0; 3], [1.0; 3], [0.1, 0.5, 0.8], [1.0, 0.0, 0.0]] {
            for (input, output) in rgb.into_iter().zip(settings.color(rgb)) {
                assert!((input - output).abs() < 1e-12);
            }
        }
        let lut = settings.lut();
        assert_eq!(lut.len(), 17 * 17 * 17 * 4);
        assert_eq!(&lut[..4], &[0, 0, 0, 255]);
        assert_eq!(&lut[64..68], &[255, 0, 0, 255]);
        assert_eq!(&lut[lut.len() - 4..], &[255, 255, 255, 255]);
    }

    #[test]
    fn every_color_control_changes_pixels_and_extremes_remain_finite() {
        let sample = [0.2, 0.5, 0.7];
        for (property, _) in VideoAdjustmentProperty::ALL {
            let mut settings = VideoAdjustments::default();
            settings.set(property, 80);
            if !matches!(
                property,
                VideoAdjustmentProperty::Sharpness
                    | VideoAdjustmentProperty::Grain
                    | VideoAdjustmentProperty::Vignette
            ) {
                assert_ne!(settings.color(sample), sample, "{property:?}");
            }
        }
        let mut settings = VideoAdjustments::default();
        for (property, _) in VideoAdjustmentProperty::ALL {
            settings.set(property, 100);
        }
        for color in [[0.0; 3], [1.0; 3], sample] {
            assert!(
                settings
                    .color(color)
                    .iter()
                    .all(|value| value.is_finite() && (0.0..=1.0).contains(value))
            );
        }
    }
}

impl VideoAdjustmentProperty {
    pub const ALL: [(Self, &'static str); 13] = [
        (Self::Exposure, "Exposure"),
        (Self::Brightness, "Brightness"),
        (Self::Contrast, "Contrast"),
        (Self::Saturation, "Saturation"),
        (Self::Vibrance, "Vibrance"),
        (Self::Warmth, "Warmth"),
        (Self::Tint, "Tint"),
        (Self::Highlights, "Highlights"),
        (Self::Shadows, "Shadows"),
        (Self::Sharpness, "Sharpness"),
        (Self::Fade, "Fade"),
        (Self::Grain, "Grain"),
        (Self::Vignette, "Vignette"),
    ];
    pub fn minimum(self) -> i16 {
        match self {
            Self::Sharpness | Self::Fade | Self::Grain | Self::Vignette => 0,
            _ => -100,
        }
    }
}

/// Exposure uses hundredths of a two-stop range; other controls use -100..100
/// or 0..100. Zero is always neutral. Source media is never modified.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoAdjustments {
    pub exposure: i16,
    pub brightness: i16,
    pub contrast: i16,
    pub saturation: i16,
    pub vibrance: i16,
    pub warmth: i16,
    pub tint: i16,
    pub highlights: i16,
    pub shadows: i16,
    pub sharpness: i16,
    pub fade: i16,
    pub grain: i16,
    pub vignette: i16,
}

impl VideoAdjustments {
    pub fn get(self, property: VideoAdjustmentProperty) -> i16 {
        use VideoAdjustmentProperty::*;
        match property {
            Exposure => self.exposure,
            Brightness => self.brightness,
            Contrast => self.contrast,
            Saturation => self.saturation,
            Vibrance => self.vibrance,
            Warmth => self.warmth,
            Tint => self.tint,
            Highlights => self.highlights,
            Shadows => self.shadows,
            Sharpness => self.sharpness,
            Fade => self.fade,
            Grain => self.grain,
            Vignette => self.vignette,
        }
    }
    pub fn set(&mut self, property: VideoAdjustmentProperty, value: i16) {
        use VideoAdjustmentProperty::*;
        match property {
            Exposure => self.exposure = value,
            Brightness => self.brightness = value,
            Contrast => self.contrast = value,
            Saturation => self.saturation = value,
            Vibrance => self.vibrance = value,
            Warmth => self.warmth = value,
            Tint => self.tint = value,
            Highlights => self.highlights = value,
            Shadows => self.shadows = value,
            Sharpness => self.sharpness = value,
            Fade => self.fade = value,
            Grain => self.grain = value,
            Vignette => self.vignette = value,
        }
    }
    pub fn valid(self) -> bool {
        VideoAdjustmentProperty::ALL
            .iter()
            .all(|(property, _)| (property.minimum()..=100).contains(&self.get(*property)))
    }
    pub fn neutral(self) -> bool {
        self == Self::default()
    }

    /// Quantized spatial factors shared with the GPU. The neutral grain value
    /// is 128; vignette 255 means no darkening. Calculate once per source size.
    pub fn spatial_factors(self, x: u32, y: u32, width: u32, height: u32) -> (u8, u8) {
        let u = (f64::from(x) + 0.5) / f64::from(width.max(1));
        let v = (f64::from(y) + 0.5) / f64::from(height.max(1));
        let radius = ((u - 0.5).powi(2) * 4.0 + (v - 0.5).powi(2) * 4.0) / 2.0;
        let falloff = ((radius - 0.2) / 0.8).clamp(0.0, 1.0);
        let mask = 1.0 - f64::from(self.vignette) / 100.0 * 0.85 * falloff.powi(2);
        // Pixel-sized, deterministic triangular noise: no repeating reference
        // grid, time seed, colored speckles, or resize-dependent noise blocks.
        let mut seed = x.wrapping_mul(1973) ^ y.wrapping_mul(9277) ^ 0x68bc21eb;
        seed = (seed ^ (seed >> 16)).wrapping_mul(0x7feb352d);
        seed = (seed ^ (seed >> 15)).wrapping_mul(0x846ca68b);
        seed ^= seed >> 16;
        let noise = (f64::from((seed & 65535) + (seed >> 16)) / 65535.0 - 1.0)
            * f64::from(self.grain) / 100.0 * 0.20 * 255.0;
        ((mask * 255.0).round().clamp(0.0,255.0) as u8, (noise + 128.0).round().clamp(0.0,255.0) as u8)
    }

    pub fn color(self, mut rgb: [f64; 3]) -> [f64; 3] {
        let exposure = 2_f64.powf(f64::from(self.exposure) / 50.0);
        for c in &mut rgb {
            *c *= exposure;
        }
        let luma = rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722;
        let hi = luma.clamp(0.0, 1.0).powi(2);
        let shadow = (1.0 - luma.clamp(0.0, 1.0)).powi(2);
        let tone = f64::from(self.highlights) / 100.0 * hi * 0.35
            + f64::from(self.shadows) / 100.0 * shadow * 0.35;
        let warmth = f64::from(self.warmth) / 100.0 * 0.12;
        let tint = f64::from(self.tint) / 100.0 * 0.10;
        rgb[0] += warmth + tint * 0.5;
        rgb[1] -= tint;
        rgb[2] += -warmth + tint * 0.5;
        let contrast = 2_f64.powf(f64::from(self.contrast) / 100.0);
        for c in &mut rgb {
            *c = ((*c + tone - 0.5) * contrast + 0.5 + f64::from(self.brightness) / 100.0 * 0.25)
                .clamp(0.0, 1.0);
        }
        let luma = rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722;
        let chroma =
            rgb.iter().copied().fold(0.0, f64::max) - rgb.iter().copied().fold(1.0, f64::min);
        // Vibrance preferentially affects muted colors; saturation is uniform.
        let saturation = (1.0 + f64::from(self.saturation) / 100.0)
            * (1.0 + f64::from(self.vibrance) / 100.0 * (1.0 - chroma));
        for c in &mut rgb {
            *c = (luma + (*c - luma) * saturation).clamp(0.0, 1.0);
            let fade = f64::from(self.fade) / 100.0;
            *c = *c * (1.0 - fade * 0.30) + fade * 0.12;
        }
        rgb
    }

    /// Identical quantized LUT consumed by the GPU and FFmpeg (R changes
    /// fastest, then G, then B). Both use trilinear interpolation.
    pub fn lut(self) -> Vec<u8> {
        let mut data = Vec::with_capacity(17 * 17 * 17 * 4);
        for b in 0..17 {
            for g in 0..17 {
                for r in 0..17 {
                    for value in self.color([r as f64 / 16.0, g as f64 / 16.0, b as f64 / 16.0]) {
                        data.push((value * 255.0).round().clamp(0.0, 255.0) as u8);
                    }
                    data.push(255);
                }
            }
        }
        data
    }

    pub fn cube(self) -> String {
        let mut cube = String::from(
            "TITLE \"Kelios video adjustments\"\nLUT_3D_SIZE 17\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 1 1 1\n",
        );
        for rgba in self.lut().chunks_exact(4) {
            cube.push_str(&format!(
                "{:.9} {:.9} {:.9}\n",
                f64::from(rgba[0]) / 255.0,
                f64::from(rgba[1]) / 255.0,
                f64::from(rgba[2]) / 255.0
            ));
        }
        cube
    }
}
