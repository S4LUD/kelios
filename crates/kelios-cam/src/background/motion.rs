//! Bounded backward block matching aligns an inference silhouette to the live
//! camera pose. No inference waits, frame queue, capture changes or FPS limiter.
use super::*;
const SIDE: usize = 64;
const GRID: usize = 9;
const SEARCH: i32 = 6;
const SEARCH_SIDE: usize = (SEARCH * 2 + 1) as usize;
type Rgb = [u8; 3];

#[derive(Default)]
pub(super) struct MaskMotion {
    reference: Vec<Rgb>,
    current: Vec<Rgb>,
    reference_key: Option<(u64, u32, u32)>,
    result_key: Option<(u64, u64, u32, u32)>,
    result: Vec<u8>,
    moved: bool,
}

impl MaskMotion {
    pub(super) fn clear(&mut self) {
        self.reference_key = None;
        self.result_key = None;
    }
    pub(super) fn align(&mut self, raw: &CamFrame, mask: &PersonMask) -> Option<&[u8]> {
        let pixels = (raw.width as usize).checked_mul(raw.height as usize)?;
        let bytes = pixels.checked_mul(4)?;
        if mask.frame.width != raw.width
            || mask.frame.height != raw.height
            || raw.data.len() != bytes
            || mask.frame.data.len() != bytes
            || mask.alpha.len() != pixels
        {
            self.clear();
            return None;
        }
        if raw.sequence == mask.frame.sequence || raw.width < 64 || raw.height < 64 {
            return None;
        }
        let key = (raw.sequence, mask.frame.sequence, raw.width, raw.height);
        if self.result_key == Some(key) {
            return self.moved.then_some(self.result.as_slice());
        }
        let reference_key = (mask.frame.sequence, raw.width, raw.height);
        if self.reference_key != Some(reference_key) {
            sample(&mask.frame, &mut self.reference);
            self.reference_key = Some(reference_key);
        }
        sample(raw, &mut self.current);
        normalize_exposure(&self.reference, &mut self.current, mask);
        let mut flow = [[0.0f32; 2]; GRID * GRID];
        let mut seeds = [false; GRID * GRID];
        for gy in 0..GRID {
            for gx in 0..GRID {
                let x = (gx * (SIDE - 1) / (GRID - 1)) as i32;
                let y = (gy * (SIDE - 1) / (GRID - 1)) as i32;
                let zero = cost(&self.reference, &self.current, x, y, 0, 0);
                let mut best = (zero, 0, 0);
                let mut scores = [u32::MAX; SEARCH_SIDE * SEARCH_SIDE];
                for dy in -SEARCH..=SEARCH {
                    for dx in -SEARCH..=SEARCH {
                        if x + dx < 0
                            || x + dx >= SIDE as i32
                            || y + dy < 0
                            || y + dy >= SIDE as i32
                        {
                            continue;
                        }
                        let score = cost(&self.reference, &self.current, x, y, dx, dy);
                        scores[((dy + SEARCH) as usize) * SEARCH_SIDE + (dx + SEARCH) as usize] =
                            score;
                        // Ties prefer the least motion, not an arbitrary search corner.
                        if score < best.0
                            || score == best.0
                                && dx * dx + dy * dy < best.1 * best.1 + best.2 * best.2
                        {
                            best = (score, dx, dy);
                        }
                    }
                }
                let index = gy * GRID + gx;
                let moving = (best.1 != 0 || best.2 != 0) && best.0 * 5 < zero * 4;
                // A lower cost than zero alone is not evidence of motion:
                // repeated textures can have several equally good matches.
                // Ignore immediate neighbours (the subpixel minimum's basin),
                // but require separation from every other displacement.
                let distinct = scores.iter().enumerate().all(|(i, &score)| {
                    let dx = i as i32 % SEARCH_SIDE as i32 - SEARCH - best.1;
                    let dy = i as i32 / SEARCH_SIDE as i32 - SEARCH - best.2;
                    dx * dx + dy * dy <= 4 || score > best.0 + (best.0 / 8).max(1)
                });
                let good = best.0 < 75 * 20 && (!moving || distinct) && (moving || zero < 75 * 14);
                if good && foreground_near(mask, x + best.1, y + best.2) {
                    seeds[index] = true;
                    if moving {
                        let refine = |axis: usize| {
                            let (dx, dy) = (best.1, best.2);
                            let lo = cost(
                                &self.reference,
                                &self.current,
                                x,
                                y,
                                dx - i32::from(axis == 0),
                                dy - i32::from(axis == 1),
                            ) as f32;
                            let hi = cost(
                                &self.reference,
                                &self.current,
                                x,
                                y,
                                dx + i32::from(axis == 0),
                                dy + i32::from(axis == 1),
                            ) as f32;
                            let mid = best.0 as f32;
                            let curvature = lo + hi - 2.0 * mid;
                            if curvature > 0.0 {
                                ((lo - hi) / (2.0 * curvature)).clamp(-0.5, 0.5)
                            } else {
                                0.0
                            }
                        };
                        flow[index] = [best.1 as f32 + refine(0), best.2 as f32 + refine(1)];
                    }
                }
            }
        }
        // Reject isolated or incoherent motion vectors (e.g. a spinning fan
        // or background movement near the shoulder) that lack spatial consensus
        // across neighboring subject cells.
        let raw_flow = flow;
        for gy in 0..GRID {
            for gx in 0..GRID {
                let i = gy * GRID + gx;
                let v = raw_flow[i];
                if v[0] == 0.0 && v[1] == 0.0 {
                    continue;
                }
                let mut agreeing = 0usize;
                for ny in gy.saturating_sub(1)..=(gy + 1).min(GRID - 1) {
                    for nx in gx.saturating_sub(1)..=(gx + 1).min(GRID - 1) {
                        if nx == gx && ny == gy {
                            continue;
                        }
                        let u = raw_flow[ny * GRID + nx];
                        if (u[0] != 0.0 || u[1] != 0.0)
                            && v[0] * u[0] + v[1] * u[1] > 0.0
                            && (v[0] - u[0]).abs() <= 3.0
                            && (v[1] - u[1]).abs() <= 3.0
                        {
                            agreeing += 1;
                        }
                    }
                }
                if agreeing < 1 {
                    flow[i] = [0.0, 0.0];
                }
            }
        }
        self.moved = flow.iter().any(|v| v[0] != 0.0 || v[1] != 0.0);
        self.result_key = Some(key);
        if !self.moved {
            return None;
        }
        // Background texture must not pin a moving subject boundary in place.
        // Extend reliable subject vectors through unclassified/background cells.
        let original = flow;
        for i in 0..flow.len() {
            if !seeds[i]
                && let Some(nearest) = (0..flow.len()).filter(|&j| seeds[j]).min_by_key(|&j| {
                    let dx = (i % GRID) as i32 - (j % GRID) as i32;
                    let dy = (i / GRID) as i32 - (j / GRID) as i32;
                    dx * dx + dy * dy
                })
            {
                flow[i] = original[nearest];
            }
        }
        let (w, h) = (raw.width as usize, raw.height as usize);
        self.result.resize(w * h, 0);
        for y in 0..h {
            let fy = y as f32 * (GRID - 1) as f32 / (h - 1) as f32;
            let iy = fy as usize;
            let ty = fy - iy as f32;
            let ny = (iy + 1).min(GRID - 1);
            let mut row = [[0.0; 2]; GRID];
            for gx in 0..GRID {
                for axis in 0..2 {
                    row[gx][axis] = (flow[iy * GRID + gx][axis] * (1.0 - ty)
                        + flow[ny * GRID + gx][axis] * ty)
                        * if axis == 0 {
                            w as f32 / SIDE as f32
                        } else {
                            h as f32 / SIDE as f32
                        };
                }
            }
            // Flow is linear inside a cell: increment source coordinates,
            // instead of interpolating a four-point vector at every pixel.
            for gx in 0..GRID - 1 {
                let start = (gx * (w - 1)).div_ceil(GRID - 1);
                let end = if gx == GRID - 2 {
                    w
                } else {
                    ((gx + 1) * (w - 1)).div_ceil(GRID - 1)
                };
                let t = start as f32 * (GRID - 1) as f32 / (w - 1) as f32 - gx as f32;
                let delta = [row[gx + 1][0] - row[gx][0], row[gx + 1][1] - row[gx][1]];
                let step = (GRID - 1) as f32 / (w - 1) as f32;
                let mut sx = start as f32 + row[gx][0] + delta[0] * t;
                let mut sy = y as f32 + row[gx][1] + delta[1] * t;
                for x in start..end {
                    self.result[y * w + x] = alpha_at(&mask.alpha, w, h, sx, sy);
                    sx += 1.0 + delta[0] * step;
                    sy += delta[1] * step;
                }
            }
        }
        Some(&self.result)
    }
}

fn sample(frame: &CamFrame, out: &mut Vec<Rgb>) {
    out.resize(SIDE * SIDE, [0; 3]);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let sx =
                ((2 * x + 1) * frame.width as usize / (2 * SIDE)).min(frame.width as usize - 1);
            let sy =
                ((2 * y + 1) * frame.height as usize / (2 * SIDE)).min(frame.height as usize - 1);
            let i = (sy * frame.width as usize + sx) * 4;
            out[y * SIDE + x].copy_from_slice(&frame.data[i..i + 3]);
        }
    }
}
// Camera auto-exposure is not subject motion. A robust background-only RGB
// offset prevents a lighting change from becoming a false displacement.
fn normalize_exposure(old: &[Rgb], new: &mut [Rgb], mask: &PersonMask) {
    let mut histogram = [[0u16; 511]; 3];
    let mut count = 0;
    let (w, h) = (mask.frame.width as usize, mask.frame.height as usize);
    for (i, (a, b)) in old.iter().zip(new.iter()).enumerate() {
        let x = ((2 * (i % SIDE) + 1) * w / (2 * SIDE)).min(w - 1);
        let y = ((2 * (i / SIDE) + 1) * h / (2 * SIDE)).min(h - 1);
        if mask.alpha[y * w + x] >= 64 {
            continue;
        }
        count += 1;
        for c in 0..3 {
            histogram[c][(i16::from(b[c]) - i16::from(a[c]) + 255) as usize] += 1;
        }
    }
    if count < 64 {
        return;
    }
    let offset = histogram.map(|bins| {
        let mut total = 0;
        bins.iter()
            .position(|&n| {
                total += usize::from(n);
                total > count / 2
            })
            .unwrap_or(255) as i16
            - 255
    });
    for pixel in new {
        for c in 0..3 {
            pixel[c] = (i16::from(pixel[c]) - offset[c]).clamp(0, 255) as u8;
        }
    }
}
fn cost(old: &[Rgb], new: &[Rgb], x: i32, y: i32, dx: i32, dy: i32) -> u32 {
    let mut score = 0;
    let index = |x: i32, y: i32| {
        y.clamp(0, SIDE as i32 - 1) as usize * SIDE + x.clamp(0, SIDE as i32 - 1) as usize
    };
    for py in -2..=2 {
        for px in -2..=2 {
            let a = old[index(x + px + dx, y + py + dy)];
            let b = new[index(x + px, y + py)];
            for c in 0..3 {
                score += u32::from(a[c].abs_diff(b[c]));
            }
        }
    }
    score
}
fn foreground_near(mask: &PersonMask, x: i32, y: i32) -> bool {
    let (w, h) = (mask.frame.width as usize, mask.frame.height as usize);
    (-2..=2).any(|dy| {
        (-2..=2).any(|dx| {
            let sx = ((x + dx).clamp(0, SIDE as i32 - 1) as usize * w / SIDE).min(w - 1);
            let sy = ((y + dy).clamp(0, SIDE as i32 - 1) as usize * h / SIDE).min(h - 1);
            mask.alpha[sy * w + sx] > 128
        })
    })
}
fn alpha_at(alpha: &[u8], w: usize, h: usize, x: f32, y: f32) -> u8 {
    // The sensor ends here, not the person. Zero padding invented background
    // wedges when a cropped torso moved vertically. Extend the nearest known
    // edge instead; a fresh segmentation still owns any observed clearing.
    let (x, y) = if x < 0.0 || y < 0.0 || x > (w - 1) as f32 || y > (h - 1) as f32 {
        (x.clamp(0.0, (w - 1) as f32), y.clamp(0.0, (h - 1) as f32))
    } else {
        (x, y)
    };
    let (ix, iy) = (x as usize, y as usize);
    let (nx, ny) = ((ix + 1).min(w - 1), (iy + 1).min(h - 1));
    let [a, b, c, d] = [
        alpha[iy * w + ix],
        alpha[iy * w + nx],
        alpha[ny * w + ix],
        alpha[ny * w + nx],
    ];
    if a == b && a == c && a == d {
        return a;
    }
    let (tx, ty) = (x - ix as f32, y - iy as f32);
    let top = f32::from(a) * (1.0 - tx) + f32::from(b) * tx;
    let bottom = f32::from(c) * (1.0 - tx) + f32::from(d) * tx;
    (top * (1.0 - ty) + bottom * ty).round() as u8
}

#[cfg(test)]
#[path = "motion_tests.rs"]
mod tests;
