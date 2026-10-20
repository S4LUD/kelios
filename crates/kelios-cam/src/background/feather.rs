//! Spatial-only matte feathering. Camera RGB and temporal history stay untouched.

#[derive(Default)]
pub(super) struct MaskFeather {
    horizontal: Vec<u16>,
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
}

#[cfg(test)]
#[path = "feather_tests.rs"]
mod tests;
