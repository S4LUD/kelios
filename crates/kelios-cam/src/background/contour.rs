//! Level-set contour smoothing for the person matte.
//!
//! The segmentation model is noisy along hair and shoulders: single pixels
//! flip class between updates, thin strands appear and vanish, and small
//! holes open. Thresholding that field directly makes the outline pop.
//! Instead the probability field is blurred and re-sharpened around 0.5, so
//! the outline becomes a smooth curve. A flipped boundary pixel then moves
//! the curve by a fraction of a pixel instead of snapping a whole pixel, thin
//! protrusions fall below the threshold, and tiny holes fill. Stateless:
//! temporal history stays in `MaskStabilizer`, which is aligned to the pose.
use super::{MODEL_HEIGHT, MODEL_WIDTH};

/// Gaussian sigma in model pixels (256x256). About 2 px rounds hair noise
/// without moving straight edges, which stay at the 0.5 level.
const SIGMA: f32 = 2.2;
const RADIUS: usize = 6;
/// Sharpening gain around 0.5. Higher is crisper; 2.2 leaves a soft edge
/// about 4-5 model pixels wide that upscales to a natural feather.
const GAIN: f32 = 2.2;

pub(super) struct ContourSmoother {
    kernel: [f32; RADIUS + 1],
    horizontal: Vec<f32>,
    output: Vec<f32>,
}

impl Default for ContourSmoother {
    fn default() -> Self {
        let mut kernel = [0.0; RADIUS + 1];
        for (offset, weight) in kernel.iter_mut().enumerate() {
            let x = offset as f32;
            *weight = (-(x * x) / (2.0 * SIGMA * SIGMA)).exp();
        }
        let total = kernel[0] + 2.0 * kernel[1..].iter().sum::<f32>();
        for weight in &mut kernel {
            *weight /= total;
        }
        Self {
            kernel,
            horizontal: Vec::new(),
            output: Vec::new(),
        }
    }
}

impl ContourSmoother {
    /// Returns the smoothed matte. Input that is not model-sized is returned
    /// unchanged rather than guessed at.
    pub(super) fn smooth<'a>(&'a mut self, alpha: &'a [f32]) -> &'a [f32] {
        if alpha.len() != MODEL_WIDTH * MODEL_HEIGHT {
            return alpha;
        }
        self.horizontal.resize(alpha.len(), 0.0);
        self.output.resize(alpha.len(), 0.0);
        for y in 0..MODEL_HEIGHT {
            let row = &alpha[y * MODEL_WIDTH..(y + 1) * MODEL_WIDTH];
            let target = &mut self.horizontal[y * MODEL_WIDTH..(y + 1) * MODEL_WIDTH];
            for (x, value) in target.iter_mut().enumerate() {
                let mut sum = self.kernel[0] * row[x];
                for offset in 1..=RADIUS {
                    let left = row[x.saturating_sub(offset)];
                    let right = row[(x + offset).min(MODEL_WIDTH - 1)];
                    sum += self.kernel[offset] * (left + right);
                }
                *value = sum;
            }
        }
        for y in 0..MODEL_HEIGHT {
            for x in 0..MODEL_WIDTH {
                let mut sum = self.kernel[0] * self.horizontal[y * MODEL_WIDTH + x];
                for offset in 1..=RADIUS {
                    let up = self.horizontal[y.saturating_sub(offset) * MODEL_WIDTH + x];
                    let down =
                        self.horizontal[(y + offset).min(MODEL_HEIGHT - 1) * MODEL_WIDTH + x];
                    sum += self.kernel[offset] * (up + down);
                }
                let t = ((sum - 0.5) * GAIN + 0.5).clamp(0.0, 1.0);
                self.output[y * MODEL_WIDTH + x] = t * t * (3.0 - 2.0 * t);
            }
        }
        &self.output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(f: impl Fn(usize, usize) -> f32) -> Vec<f32> {
        (0..MODEL_WIDTH * MODEL_HEIGHT)
            .map(|i| f(i % MODEL_WIDTH, i / MODEL_WIDTH))
            .collect()
    }

    #[test]
    fn solid_regions_stay_solid_and_a_straight_edge_does_not_move() {
        let mut smoother = ContourSmoother::default();
        let input = field(|x, _| if x >= 128 { 1.0 } else { 0.0 });
        let out = smoother.smooth(&input).to_vec();
        let row = &out[100 * MODEL_WIDTH..101 * MODEL_WIDTH];
        assert_eq!(row[10], 0.0);
        assert_eq!(row[245], 1.0);
        assert!(row.windows(2).all(|v| v[0] <= v[1]), "monotonic edge");
        // The half-way point stays on the original boundary.
        assert!(row[127] < 0.5 && row[128] > 0.5);
    }

    #[test]
    fn a_flipped_boundary_pixel_moves_the_outline_by_a_fraction_not_a_pixel() {
        let mut smoother = ContourSmoother::default();
        let base = field(|x, _| if x >= 128 { 1.0 } else { 0.0 });
        let before = smoother.smooth(&base).to_vec();
        let noisy = field(|x, y| {
            if x >= 128 || (x == 127 && y == 100) {
                1.0
            } else {
                0.0
            }
        });
        let after = smoother.smooth(&noisy).to_vec();
        let at = 100 * MODEL_WIDTH + 126;
        assert!(
            (after[at] - before[at]).abs() < 0.25,
            "one noisy pixel must not pop the edge: {} -> {}",
            before[at],
            after[at]
        );
    }

    #[test]
    fn thin_strands_and_small_noise_blobs_vanish_and_small_holes_fill() {
        let mut smoother = ContourSmoother::default();
        let strand = field(|x, y| if (127..=128).contains(&x) && y < 100 { 1.0 } else { 0.0 });
        let out = smoother.smooth(&strand).to_vec();
        assert!(out[50 * MODEL_WIDTH + 127] < 0.15, "2 px strand removed");
        let hole = field(|x, y| if x == 128 && y == 128 { 0.0 } else { 1.0 });
        let out = smoother.smooth(&hole).to_vec();
        assert!(out[128 * MODEL_WIDTH + 128] > 0.95, "1 px hole filled");
    }

    #[test]
    fn wrong_sized_input_is_passed_through() {
        let mut smoother = ContourSmoother::default();
        let tiny = [0.3f32, 0.9];
        assert_eq!(smoother.smooth(&tiny), &tiny);
    }
}
