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
    /// Consecutive updates a settled pixel has been asked to flip class
    /// without any camera-pixel change nearby (model noise, not motion).
    pending_flip: Vec<u8>,
    /// Pixels where a background-to-foreground flip has visual support:
    /// the camera image changed there, or settled foreground is close enough
    /// that this is plausibly an edge following real motion.
    supported: Vec<bool>,
    scratch: Vec<bool>,
    near_foreground: Vec<bool>,
}

/// Mean per-channel change (0..1) that counts as real image change rather
/// than sensor noise at the 2x2 box-averaged model resolution.
const PIXEL_CHANGE: f32 = 0.07;
/// Radius, in model pixels, around changed camera pixels where the mask is
/// allowed to follow the new class immediately (covers aligned edge slop).
const CHANGE_REACH: usize = 3;
/// A head/shoulder edge can move this far between inference updates, even
/// when hair-on-dark-room contrast leaves the camera pixels almost unchanged.
const EDGE_REACH: usize = 12;

/// Separable square dilation of `flags` by `radius`, using `scratch`.
fn dilate(flags: &mut [bool], scratch: &mut Vec<bool>, radius: usize) {
    scratch.clear();
    scratch.resize(flags.len(), false);
    for y in 0..MODEL_HEIGHT {
        let row = &flags[y * MODEL_WIDTH..(y + 1) * MODEL_WIDTH];
        let target = &mut scratch[y * MODEL_WIDTH..(y + 1) * MODEL_WIDTH];
        for x in 0..MODEL_WIDTH {
            let lo = x.saturating_sub(radius);
            let hi = (x + radius).min(MODEL_WIDTH - 1);
            target[x] = row[lo..=hi].iter().any(|&v| v);
        }
    }
    for y in 0..MODEL_HEIGHT {
        let lo = y.saturating_sub(radius);
        let hi = (y + radius).min(MODEL_HEIGHT - 1);
        for x in 0..MODEL_WIDTH {
            flags[y * MODEL_WIDTH + x] = (lo..=hi).any(|yy| scratch[yy * MODEL_WIDTH + x]);
        }
    }
}

impl MaskStabilizer {
    pub(super) fn clear(&mut self) {
        self.alpha.clear();
        self.previous_rgb.clear();
        self.pending_flip.clear();
        self.motion.clear();
    }

    /// Builds `supported`: where the camera image changed, or near settled
    /// foreground. A background-to-foreground flip anywhere else has no
    /// visual evidence and must be confirmed by a second update.
    fn mark_supported(&mut self, rgb: &[f32], count: usize) {
        self.supported.clear();
        self.supported.resize(count, false);
        for (i, flag) in self.supported.iter_mut().enumerate() {
            let delta = (0..3)
                .map(|c| (rgb[c * count + i] - self.previous_rgb[c * count + i]).abs())
                .sum::<f32>()
                / 3.0;
            *flag = delta > PIXEL_CHANGE;
        }
        dilate(&mut self.supported, &mut self.scratch, CHANGE_REACH);
        self.near_foreground.clear();
        self.near_foreground
            .extend(self.alpha.iter().map(|&value| value >= 0.9));
        dilate(&mut self.near_foreground, &mut self.scratch, EDGE_REACH);
        for (flag, &near) in self.supported.iter_mut().zip(&self.near_foreground) {
            *flag |= near;
        }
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
        let edge_weight = (-dt / 0.15).exp();
        self.mark_supported(rgb, count);
        self.pending_flip.resize(count, 0);
        for i in 0..count {
            let old = self.alpha[i];
            let new = self.edges.output[i];
            // A settled background pixel asked to become foreground where the
            // camera image did not change is a one-update model blip (e.g. a
            // dark chair merging with a dark shirt). Require a second
            // consecutive update to agree. Clearing foreground stays immediate
            // so a vacated area never ghosts.
            let flip = old <= 0.1 && new >= 0.6;
            if flip && !self.supported[i] && self.pending_flip[i] == 0 {
                self.pending_flip[i] = 1;
                continue;
            }
            self.pending_flip[i] = 0;
            let confident_background = new <= 0.02;
            let confident_foreground = new >= 0.98;
            if confident_background
                || confident_foreground
                || (old >= 0.9 && old - new >= 0.25)
            {
                // Classification, not time or RGB contrast, owns the cutout.
                // No 80 ms hold, foreground fade-out or person fade-in.
                self.alpha[i] = new;
                continue;
            }
            // History has already been aligned to the current pose. Smooth
            // uncertainty across the full face/hair transition band without
            // treating sensor/exposure noise as motion.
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
    if sw >= MODEL_WIDTH * 2 && sh >= MODEL_HEIGHT * 2 {
        // 2x2 area box-sampling suppresses spatial aliasing and sensor noise
        // along hair and face contours before segmentation inference.
        for y in 0..MODEL_HEIGHT {
            let y0 = (y * sh / MODEL_HEIGHT).min(sh - 1);
            let y1 = ((y * 2 + 1) * sh / (MODEL_HEIGHT * 2)).min(sh - 1);
            for x in 0..MODEL_WIDTH {
                let x0 = (x * sw / MODEL_WIDTH).min(sw - 1);
                let x1 = ((x * 2 + 1) * sw / (MODEL_WIDTH * 2)).min(sw - 1);
                let p00 = (y0 * sw + x0) * 4;
                let p01 = (y0 * sw + x1) * 4;
                let p10 = (y1 * sw + x0) * 4;
                let p11 = (y1 * sw + x1) * 4;
                let target = y * MODEL_WIDTH + x;
                for (plane, channel) in [(0, 2), (1, 1), (2, 0)] {
                    let sum = u16::from(frame.data[p00 + channel])
                        + u16::from(frame.data[p01 + channel])
                        + u16::from(frame.data[p10 + channel])
                        + u16::from(frame.data[p11 + channel]);
                    input[plane * MODEL_WIDTH * MODEL_HEIGHT + target] =
                        f32::from(sum) * (1.0 / (4.0 * 255.0));
                }
            }
        }
        return true;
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
