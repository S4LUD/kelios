use super::*;

pub(super) fn clean_alpha(value: f32) -> f32 {
    let x = ((value - 0.08) / 0.84).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// RGB-guided current-frame cleanup and motion-aligned history stabilize
/// uncertain edges. Camera brightness noise must not disable that smoothing.
/// Confident background results never retain the previous silhouette.
/// History stays model-sized; capture/compositing never wait for this worker.
#[derive(Default)]
pub(super) struct MaskStabilizer {
    pub(super) alpha: Vec<f32>,
    previous_rgb: Vec<f32>,
    motion: super::motion::MaskMotion,
    motion_sequence: u64,
    edges: super::edges::EdgeRefiner,
}

impl MaskStabilizer {
    pub(super) fn clear(&mut self) {
        self.alpha.clear();
        self.previous_rgb.clear();
        self.motion.clear();
    }

    pub(super) fn update(
        &mut self,
        current: impl ExactSizeIterator<Item = f32>,
        rgb: &[f32],
        elapsed: Duration,
    ) {
        let count = current.len();
        self.edges.update(current, rgb);
        // Long gaps and geometry/effect resets must not inherit an old pose.
        if self.alpha.len() != count
            || self.previous_rgb.len() != rgb.len()
            || count != MODEL_WIDTH * MODEL_HEIGHT
            || rgb.len() != count * 3
            || elapsed >= Duration::from_millis(250)
        {
            self.clear();
            self.alpha.extend_from_slice(&self.edges.output);
            self.previous_rgb.extend_from_slice(rgb);
            return;
        }
        // Stabilize the same pose, not the previous pose: otherwise even a
        // correctly aligned live mask retains a delayed head/shoulder edge.
        let frame = |rgb: &[f32], sequence| CamFrame {
            data: (0..count)
                .flat_map(|i| {
                    [
                        (rgb[count * 2 + i] * 255.0).round() as u8,
                        (rgb[count + i] * 255.0).round() as u8,
                        (rgb[i] * 255.0).round() as u8,
                        255,
                    ]
                })
                .collect::<Vec<_>>()
                .into(),
            width: MODEL_WIDTH as u32,
            height: MODEL_HEIGHT as u32,
            sequence,
        };
        self.motion_sequence = self.motion_sequence.wrapping_add(2);
        let old = PersonMask {
            frame: frame(&self.previous_rgb, self.motion_sequence),
            alpha: Arc::new(
                self.alpha
                    .iter()
                    .map(|v| (v * 255.0).round() as u8)
                    .collect(),
            ),
            updated_at: Instant::now(),
        };
        let current_frame = frame(rgb, self.motion_sequence + 1);
        if let Some(aligned) = self.motion.align(&current_frame, &old) {
            for (alpha, &value) in self.alpha.iter_mut().zip(aligned) {
                *alpha = f32::from(value) / 255.0;
            }
        }
        let dt = elapsed.as_secs_f32();
        let edge_weight = (-dt / 0.04).exp();
        for i in 0..count {
            let old = self.alpha[i];
            let new = self.edges.output[i];
            let confident_background = new <= 0.1;
            let confident_foreground = new >= 0.9;
            if confident_background
                || confident_foreground
                || ((old <= 0.1 || old >= 0.9) && (new - old).abs() >= 0.25)
            {
                // Classification, not time or RGB contrast, owns the cutout.
                // No 80 ms hold, foreground fade-out or person fade-in.
                self.alpha[i] = new;
                continue;
            }
            // History has already been aligned to the current pose. Smooth
            // uncertainty without treating sensor/exposure noise as motion.
            self.alpha[i] = old * edge_weight + new * (1.0 - edge_weight);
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
