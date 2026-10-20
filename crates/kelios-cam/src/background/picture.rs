//! Cached camera-only color transform. Segmentation always sees original RGB.
use super::*;
use kelios_project::CameraPicture;

#[derive(Default)]
pub(super) struct PictureProcessor {
    settings: Option<CameraPicture>,
    transform: Option<PictureTransform>,
    cached: Option<(u64, u32, u32, CamFrame)>,
}
impl PictureProcessor {
    pub(super) fn apply(&mut self, frame: &CamFrame, settings: CameraPicture) -> CamFrame {
        if settings.neutral() || !settings.valid() {
            return frame.clone();
        }
        if self.settings != Some(settings) {
            self.transform = Some(PictureTransform::new(settings));
            self.settings = Some(settings);
            self.cached = None;
        }
        if let Some((sequence, w, h, cached)) = &self.cached
            && (*sequence, *w, *h) == (frame.sequence, frame.width, frame.height)
        {
            return cached.clone();
        }
        let (w, h) = (frame.width as usize, frame.height as usize);
        if w == 0
            || h == 0
            || w.checked_mul(h).and_then(|n| n.checked_mul(4)) != Some(frame.data.len())
        {
            return frame.clone();
        }
        let mut output = frame.data.to_vec();
        let transform = self.transform.as_ref().unwrap();
        if settings.sharpness == 0 {
            for pixel in output.as_chunks_mut::<4>().0 {
                let [r, g, b] = transform.color([pixel[2], pixel[1], pixel[0]]);
                pixel[..3].copy_from_slice(&[b, g, r]);
            }
        } else {
            let source = frame.data.as_chunks::<4>().0;
            for (y, row) in output
                .as_chunks_mut::<4>()
                .0
                .chunks_exact_mut(w)
                .enumerate()
            {
                let above = &source[y.saturating_sub(1) * w..][..w];
                let center = &source[y * w..][..w];
                let below = &source[(y + 1).min(h - 1) * w..][..w];
                for (x, pixel) in row.iter_mut().enumerate() {
                    let left = center[x.saturating_sub(1)];
                    let right = center[(x + 1).min(w - 1)];
                    let rgb = std::array::from_fn(|c| {
                        let c = 2 - c;
                        let value = i32::from(center[x][c]);
                        let sum = i32::from(left[c])
                            + i32::from(right[c])
                            + i32::from(above[x][c])
                            + i32::from(below[x][c]);
                        (value + (4 * value - sum) * i32::from(settings.sharpness) / 400)
                            .clamp(0, 255) as u8
                    });
                    let [r, g, b] = transform.color(rgb);
                    pixel[..3].copy_from_slice(&[b, g, r]);
                }
            }
        }
        let result = CamFrame {
            data: output.into(),
            ..frame.clone()
        };
        self.cached = Some((frame.sequence, frame.width, frame.height, result.clone()));
        result
    }
}

struct PictureTransform {
    tone: [[i32; 256]; 3],
    saturation: i32,
}
impl PictureTransform {
    fn new(picture: CameraPicture) -> Self {
        let mut settings = picture.adjustments();
        let saturation = 100 + i32::from(settings.saturation);
        settings.saturation = 0;
        // The camera controls use independent tone curves then saturation.
        // Compile the shared color function once, rather than evaluating a
        // 3-D LUT for every pixel. Full byte precision, no RGB quantization.
        let mut tone = [[0; 256]; 3];
        let [r, g, b] = &mut tone;
        for (v, ((r, g), b)) in r.iter_mut().zip(g.iter_mut()).zip(b.iter_mut()).enumerate() {
            let color = settings.color([v as f64 / 255.0; 3]);
            let [rr, gg, bb] = color.map(|v| (v * 255.0 * 256.0).round() as i32);
            *r = rr;
            *g = gg;
            *b = bb;
        }
        Self { tone, saturation }
    }
    fn color(&self, rgb: [u8; 3]) -> [u8; 3] {
        let color = std::array::from_fn::<_, 3, _>(|c| self.tone[c][usize::from(rgb[c])]);
        // Fixed-point luma weights sum to 256. This avoids expensive floating
        // point-to-byte saturation in the per-camera-pixel hot path. Tests
        // compare every camera control against the shared color function.
        let luma = (color[0] * 54 + color[1] * 183 + color[2] * 19 + 128) / 256;
        color.map(|v| ((luma + (v - luma) * self.saturation / 100 + 128) / 256).clamp(0, 255) as u8)
    }
}

#[cfg(test)]
#[path = "picture_tests.rs"]
mod tests;
