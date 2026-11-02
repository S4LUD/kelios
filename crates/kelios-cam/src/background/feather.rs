//! Spatial and RGB-guided matte feathering. Temporal history stays untouched.

#[derive(Default)]
pub(super) struct MaskFeather {
    horizontal: Vec<u16>,
    guided: Vec<u8>,
}

impl MaskFeather {
    pub(super) fn apply(&mut self, alpha: &mut [u8], width: u32, height: u32) {
        let (w, h) = (width as usize, height as usize);
        if w < 16 || h < 16 || w.checked_mul(h) != Some(alpha.len()) {
            return;
        }
        // A narrow 5-tap binomial kernel, scaled for higher-resolution cameras.
        // Keeping intermediate precision avoids darkening the feather through
        // repeated rounding. Edge extension does not cut a cropped subject.
        let step = w.min(h).div_ceil(720).clamp(1, 4);
        self.horizontal.resize(alpha.len(), 0);
        for (source, target) in alpha
            .chunks_exact(w)
            .zip(self.horizontal.chunks_exact_mut(w))
        {
            for (x, value) in target.iter_mut().enumerate() {
                *value = u16::from(source[x.saturating_sub(2 * step)])
                    + 4 * u16::from(source[x.saturating_sub(step)])
                    + 6 * u16::from(source[x])
                    + 4 * u16::from(source[(x + step).min(w - 1)])
                    + u16::from(source[(x + 2 * step).min(w - 1)]);
            }
        }
        for (y, target) in alpha.chunks_exact_mut(w).enumerate() {
            let rows = [
                y.saturating_sub(2 * step),
                y.saturating_sub(step),
                y,
                (y + step).min(h - 1),
                (y + 2 * step).min(h - 1),
            ]
            .map(|row| &self.horizontal[row * w..(row + 1) * w]);
            for (x, value) in target.iter_mut().enumerate() {
                let sum =
                    rows[0][x] + 4 * rows[1][x] + 6 * rows[2][x] + 4 * rows[3][x] + rows[4][x];
                *value = ((sum + 128) / 256) as u8;
            }
        }
    }

    /// Joint bilateral (RGB-guided) edge refinement followed by optical feathering.
    /// Uses a generous connected-component region to drop detached corner islands
    /// (fan/chair) without ever clipping or scalloping the moving subject contour,
    /// a smooth local core-proximity gate to clear floating clouds above hair, and
    /// RGB-guided bilateral filtering for a stable Google-Meet-style edge.
    pub(super) fn apply_guided(&mut self, alpha: &mut [u8], frame: &super::CamFrame) {
        let (w, h) = (frame.width as usize, frame.height as usize);
        if w < 16
            || h < 16
            || w.checked_mul(h) != Some(alpha.len())
            || alpha.len().checked_mul(4) != Some(frame.data.len())
        {
            return;
        }
        // Step 1: Coarse 64x64 connected-component filter to drop detached islands
        // far from the person (e.g. a fan in the corner) while dilating the main
        // subject region by 3 cells so it never clips or scallops the moving head.
        let cw = w.min(64);
        let ch = h.min(64);
        let mut cell_sum = vec![0u32; cw * ch];
        let mut cell_tot = vec![0u32; cw * ch];
        for y in 0..h {
            let cy = (y * ch / h).min(ch - 1);
            let row = &alpha[y * w..(y + 1) * w];
            for (x, &a) in row.iter().enumerate() {
                let cx = (x * cw / w).min(cw - 1);
                let ci = cy * cw + cx;
                cell_sum[ci] += u32::from(a);
                cell_tot[ci] += 1;
            }
        }
        let mut solid_cells = vec![false; cw * ch];
        for i in 0..cw * ch {
            solid_cells[i] = cell_tot[i] > 0 && cell_sum[i] >= cell_tot[i] * 180;
        }
        let mut labels = vec![0u16; cw * ch];
        let mut comp_sizes = Vec::<usize>::new();
        let mut queue = Vec::<usize>::new();
        for start in 0..cw * ch {
            if !solid_cells[start] || labels[start] != 0 {
                continue;
            }
            let label = (comp_sizes.len() + 1) as u16;
            labels[start] = label;
            queue.clear();
            queue.push(start);
            let mut head = 0;
            while head < queue.len() {
                let cur = queue[head];
                head += 1;
                let (cx, cy) = (cur % cw, cur / cw);
                for ny in cy.saturating_sub(1)..=(cy + 1).min(ch - 1) {
                    for nx in cx.saturating_sub(1)..=(cx + 1).min(cw - 1) {
                        let ni = ny * cw + nx;
                        if solid_cells[ni] && labels[ni] == 0 {
                            labels[ni] = label;
                            queue.push(ni);
                        }
                    }
                }
            }
            comp_sizes.push(queue.len());
        }
        let max_comp = comp_sizes.iter().copied().max().unwrap_or(0);
        let mut allowed_cells = vec![false; cw * ch];
        if max_comp > 0 {
            for cy in 0..ch {
                for cx in 0..cw {
                    let label = labels[cy * cw + cx];
                    if label != 0 && comp_sizes[label as usize - 1] == max_comp {
                        for ny in cy.saturating_sub(3)..=(cy + 3).min(ch - 1) {
                            for nx in cx.saturating_sub(3)..=(cx + 3).min(cw - 1) {
                                allowed_cells[ny * cw + nx] = true;
                            }
                        }
                    }
                }
            }
        }

        // Step 2: Erode the solid core (3x3 minimum at step `erode_step`) so
        // noisy background clouds and thin protrusions around hair cannot seed
        // a core, then gate intermediate alpha within a circular radius `r` of
        // that eroded core (never a square Chebyshev box).
        for y in 0..h {
            let cy = (y * ch / h).min(ch - 1);
            let row = &mut alpha[y * w..(y + 1) * w];
            for (x, pixel) in row.iter_mut().enumerate() {
                let cx = (x * cw / w).min(cw - 1);
                if !allowed_cells[cy * cw + cx] {
                    *pixel = 0;
                }
            }
        }
        let erode_step = (w.min(h) / 360).clamp(1, 2);
        self.guided.resize(alpha.len(), 0);
        for y in 0..h {
            let y0 = y.saturating_sub(erode_step) * w;
            let y1 = y * w;
            let y2 = (y + erode_step).min(h - 1) * w;
            for x in 0..w {
                let x0 = x.saturating_sub(erode_step);
                let x2 = (x + erode_step).min(w - 1);
                let lo = alpha[y0 + x0]
                    .min(alpha[y0 + x])
                    .min(alpha[y0 + x2])
                    .min(alpha[y1 + x0])
                    .min(alpha[y1 + x])
                    .min(alpha[y1 + x2])
                    .min(alpha[y2 + x0])
                    .min(alpha[y2 + x])
                    .min(alpha[y2 + x2]);
                self.guided[y1 + x] = lo;
            }
        }
        let r = (w.min(h) / 200).clamp(2, 4) as isize;
        let r_sq = r * r;
        for y in 0..h {
            let row_offset = y * w;
            for x in 0..w {
                let idx = row_offset + x;
                let a = alpha[idx];
                if a == 0 || self.guided[idx] >= 216 {
                    continue;
                }
                let mut best_core = 0u8;
                for dy in -r..=r {
                    let ny = (y as isize + dy).clamp(0, h as isize - 1) as usize * w;
                    for dx in -r..=r {
                        if dx * dx + dy * dy > r_sq {
                            continue;
                        }
                        let nx = (x as isize + dx).clamp(0, w as isize - 1) as usize;
                        best_core = best_core.max(self.guided[ny + nx]);
                    }
                }
                if best_core <= 188 {
                    alpha[idx] = 0;
                } else if best_core < 220 {
                    let w_core = u16::from(best_core - 188) * 256 / 32;
                    alpha[idx] = ((u16::from(a) * w_core + 128) / 256) as u8;
                }
            }
        }

        // Step 3: Dissolve 256x256 grid stepping across the narrow transition
        // band, then snap the boundary to full-resolution RGB edges.
        self.apply(alpha, frame.width, frame.height);
        self.guided.copy_from_slice(alpha);

        let radius = (w.max(h) / 360).clamp(1, 3);
        let rgb = &frame.data;

        for y in 0..h {
            let row_offset = y * w;
            let y_offsets = [
                y.saturating_sub(2 * radius) * w,
                y.saturating_sub(radius) * w,
                row_offset,
                (y + radius).min(h - 1) * w,
                (y + 2 * radius).min(h - 1) * w,
            ];
            for x in 0..w {
                let idx = row_offset + x;
                let center_a = self.guided[idx];
                if center_a == 0 || center_a == 255 {
                    continue;
                }
                let x_coords = [
                    x.saturating_sub(2 * radius),
                    x.saturating_sub(radius),
                    x,
                    (x + radius).min(w - 1),
                    (x + 2 * radius).min(w - 1),
                ];
                let c_px = idx * 4;
                let (cb, cg, cr) = (
                    i32::from(rgb[c_px]),
                    i32::from(rgb[c_px + 1]),
                    i32::from(rgb[c_px + 2]),
                );
                const KERNEL: [u32; 5] = [1, 4, 6, 4, 1];
                let mut weighted_alpha = 0u32;
                let mut total_weight = 0u32;
                for (ky, &ry) in y_offsets.iter().enumerate() {
                    let wy = KERNEL[ky];
                    for (kx, &rx) in x_coords.iter().enumerate() {
                        let n_idx = ry + rx;
                        let n_px = n_idx * 4;
                        let dist = (cb - i32::from(rgb[n_px])).unsigned_abs()
                            + (cg - i32::from(rgb[n_px + 1])).unsigned_abs()
                            + (cr - i32::from(rgb[n_px + 2])).unsigned_abs();
                        let color_w = 256 / (1 + (dist * dist) / 384);
                        let w_total = wy * KERNEL[kx] * color_w.max(1);
                        weighted_alpha += u32::from(self.guided[n_idx]) * w_total;
                        total_weight += w_total;
                    }
                }
                let refined = ((weighted_alpha + total_weight / 2) / total_weight.max(1)) as u8;
                alpha[idx] = if refined < 42 {
                    0
                } else if refined < 148 {
                    let t = u32::from(refined - 42);
                    ((t * t * 148) / (106 * 106)) as u8
                } else {
                    refined
                };
            }
        }
        // Final sub-pixel anti-aliasing pass for a smooth optical edge.
        self.apply(alpha, frame.width, frame.height);
    }
}

#[cfg(test)]
#[path = "feather_tests.rs"]
mod tests;
