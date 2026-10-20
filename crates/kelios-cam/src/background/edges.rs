//! Current-frame, RGB-guided cleanup. Never retains a previous silhouette.
use super::*;

#[derive(Default)]
pub(super) struct EdgeRefiner {
    raw: Vec<f32>,
    pub(super) output: Vec<f32>,
}
impl EdgeRefiner {
    pub(super) fn update(&mut self, mask: impl ExactSizeIterator<Item = f32>, rgb: &[f32]) {
        self.raw.clear();
        self.raw.extend(mask.map(mask::clean_alpha));
        self.output.clear();
        self.output.extend_from_slice(&self.raw);
        let count = MODEL_WIDTH * MODEL_HEIGHT;
        if self.raw.len() != count || rgb.len() != count * 3 {
            return;
        }
        for y in 1..MODEL_HEIGHT - 1 {
            for x in 1..MODEL_WIDTH - 1 {
                let i = y * MODEL_WIDTH + x;
                let center = self.raw[i];
                let uncertain = (0.1..0.9).contains(&center);
                let mut neighbors = [0usize; 8];
                let mut n = 0;
                let mut opposite = 0;
                let mut lo = center;
                let mut hi = center;
                for ny in y - 1..=y + 1 {
                    for nx in x - 1..=x + 1 {
                        if nx == x && ny == y {
                            continue;
                        }
                        let j = ny * MODEL_WIDTH + nx;
                        neighbors[n] = j;
                        n += 1;
                        let value = self.raw[j];
                        lo = lo.min(value);
                        hi = hi.max(value);
                        if (center >= 0.5 && value <= 0.1) || (center < 0.5 && value >= 0.9) {
                            opposite += 1;
                        }
                    }
                }
                // Confident regions stay untouched, except a completely isolated
                // island/hole with no supporting image edge. Never close a strip
                // or extend a silhouette into a newly vacated region.
                if !uncertain && opposite != 8 || hi - lo < 0.02 {
                    continue;
                }
                let mut values = [center; 9];
                let mut used = 1;
                for j in neighbors {
                    let same_color =
                        (0..3).all(|c| (rgb[c * count + i] - rgb[c * count + j]).abs() <= 0.025);
                    if same_color {
                        values[used] = self.raw[j];
                        used += 1;
                    }
                }
                if used < 5 || !uncertain && used != 9 {
                    continue;
                }
                values[..used].sort_unstable_by(f32::total_cmp);
                let median = values[used / 2];
                self.output[i] = if uncertain {
                    center * 0.5 + median * 0.5
                } else {
                    median
                };
            }
        }
    }
}
