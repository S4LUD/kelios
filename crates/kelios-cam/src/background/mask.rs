use super::*;

pub(super) fn clean_alpha(value: f32) -> f32 {
    let x = ((value - 0.08) / 0.84).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Mask changes alone are not motion: uncertain hair can switch classes even
/// in a stationary image. Measure local RGB changes in the inference input,
/// retaining uncertain foreground briefly only where the source stays still.
/// All buffers are model-sized and reused; capture/compositing never wait here.
#[derive(Default)]
pub(super) struct MaskStabilizer {
    pub(super) alpha: Vec<f32>,
    previous_rgb: Vec<f32>,
    change: Vec<f32>,
    loss_age: Vec<f32>,
}

impl MaskStabilizer {
    pub(super) fn clear(&mut self) {
        self.alpha.clear();
        self.previous_rgb.clear();
        self.loss_age.clear();
    }

    pub(super) fn update(
        &mut self,
        current: impl ExactSizeIterator<Item = f32>,
        rgb: &[f32],
        elapsed: Duration,
    ) {
        let count = current.len();
        // Long gaps and geometry/effect resets must not inherit an old pose.
        if self.alpha.len() != count
            || self.previous_rgb.len() != rgb.len()
            || count != MODEL_WIDTH * MODEL_HEIGHT
            || rgb.len() != count * 3
            || elapsed >= Duration::from_millis(250)
        {
            self.clear();
            self.alpha.extend(current.map(clean_alpha));
            self.previous_rgb.extend_from_slice(rgb);
            self.loss_age.resize(count, 0.0);
            return;
        }
        self.change.resize(count, 0.0);
        for (i, change) in self.change.iter_mut().enumerate() {
            *change = (0..3)
                .map(|channel| {
                    let offset = channel * count + i;
                    (rgb[offset] - self.previous_rgb[offset]).abs()
                })
                .fold(0.0f32, f32::max);
        }
        let dt = elapsed.as_secs_f32();
        let loss_weight = (-dt / 0.18).exp();
        let gain_weight = (-dt / 0.08).exp();
        let motion_weight = (-dt / 0.006).exp();
        for (i, value) in current.enumerate() {
            let x = i % MODEL_WIDTH;
            let y = i / MODEL_WIDTH;
            // Nearby image changes also release an edge, avoiding a retained
            // silhouette immediately beside a moving hair/shoulder boundary.
            let mut change = 0.0f32;
            for ny in y.saturating_sub(1)..=(y + 1).min(MODEL_HEIGHT - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(MODEL_WIDTH - 1) {
                    change = change.max(self.change[ny * MODEL_WIDTH + nx]);
                }
            }
            let motion = ((change - 0.03) / 0.09).clamp(0.0, 1.0);
            let old = self.alpha[i];
            let new = clean_alpha(value);
            let foreground_loss = old > 0.65 && new < old - 0.15;
            if foreground_loss && motion < 0.1 {
                self.loss_age[i] += dt;
                if self.loss_age[i] < 0.08 {
                    continue;
                }
            } else {
                self.loss_age[i] = 0.0;
            }
            // Smooth stationary uncertainty, but blend toward a short time
            // constant with observed motion. No FPS cap or fixed-frame delay.
            let stable_weight = if new < old { loss_weight } else { gain_weight };
            let old_weight = stable_weight * (1.0 - motion) + motion_weight * motion;
            self.alpha[i] = old * old_weight + new * (1.0 - old_weight);
        }
        self.previous_rgb.copy_from_slice(rgb);
    }
}

/// Upscale a segmentation result once per inference result. The compositor
/// can then blend every camera frame with cheap integer arithmetic instead of
/// repeating bilinear mask sampling for every output pixel and video frame.
#[derive(Default)]
pub(super) struct MaskResizer {
    pub(super) dimensions: (u32, u32),
    pub(super) x: Vec<(usize, usize, f32)>,
    pub(super) y: Vec<(usize, usize, f32)>,
}
impl MaskResizer {
    pub(super) fn resize_into(
        &mut self,
        mask: &[f32],
        width: u32,
        height: u32,
        output: &mut Vec<u8>,
    ) {
        output.resize(width as usize * height as usize, 0);
        if width == 0 || height == 0 || mask.len() != MODEL_WIDTH * MODEL_HEIGHT {
            output.fill(0);
            return;
        }
        if self.dimensions != (width, height) {
            let axis = |length: u32, model: usize| {
                (0..length)
                    .map(|position| {
                        let at = (position as f32 + 0.5) * model as f32 / length as f32 - 0.5;
                        let lo = at.floor().max(0.0) as usize;
                        (
                            lo,
                            (lo + 1).min(model - 1),
                            (at - lo as f32).clamp(0.0, 1.0),
                        )
                    })
                    .collect::<Vec<_>>()
            };
            self.x = axis(width, MODEL_WIDTH);
            self.y = axis(height, MODEL_HEIGHT);
            self.dimensions = (width, height);
        }
        for (row, &(y0, y1, fy)) in self.y.iter().enumerate() {
            let top_row = &mask[y0 * MODEL_WIDTH..(y0 + 1) * MODEL_WIDTH];
            let bottom_row = &mask[y1 * MODEL_WIDTH..(y1 + 1) * MODEL_WIDTH];
            let target = &mut output[row * width as usize..(row + 1) * width as usize];
            for (pixel, &(x0, x1, fx)) in target.iter_mut().zip(&self.x) {
                let top = top_row[x0] * (1.0 - fx) + top_row[x1] * fx;
                let bottom = bottom_row[x0] * (1.0 - fx) + bottom_row[x1] * fx;
                *pixel = ((top * (1.0 - fy) + bottom * fy) * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
        }
    }
}

pub(super) fn preprocess_into(frame: &CamFrame, input: &mut [f32]) -> bool {
    let sw = frame.width as usize;
    let sh = frame.height as usize;
    if sw == 0
        || sh == 0
        || sw.checked_mul(sh).and_then(|size| size.checked_mul(4)) != Some(frame.data.len())
        || input.len() != 3 * MODEL_WIDTH * MODEL_HEIGHT
    {
        return false;
    }
    for y in 0..MODEL_HEIGHT {
        let sy = (y * sh / MODEL_HEIGHT).min(sh - 1);
        for x in 0..MODEL_WIDTH {
            let sx = (x * sw / MODEL_WIDTH).min(sw - 1);
            let source = (sy * sw + sx) * 4;
            let target = y * MODEL_WIDTH + x;
            input[target] = frame.data[source + 2] as f32 / 255.0;
            input[MODEL_WIDTH * MODEL_HEIGHT + target] = frame.data[source + 1] as f32 / 255.0;
            input[2 * MODEL_WIDTH * MODEL_HEIGHT + target] = frame.data[source] as f32 / 255.0;
        }
    }
    true
}
