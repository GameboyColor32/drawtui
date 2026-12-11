//! Coverage masks: how much of each pixel of a cell a glyph covers.

/// Samples per pixel along each axis when a shape's edge is smoothed.
const SUB: u16 = 4;

/// Coverage from 0 to 255 per pixel, row-major.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mask {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) alpha: Vec<u8>,
}

impl Mask {
    /// An empty mask.
    pub(crate) fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            alpha: vec![0; width * height],
        }
    }

    /// The coverage at (`x`, `y`), or 0 outside.
    #[cfg(test)]
    pub(crate) fn get(&self, x: usize, y: usize) -> u8 {
        if x < self.width && y < self.height {
            self.alpha[y * self.width + x]
        } else {
            0
        }
    }

    /// Raises the coverage at (`x`, `y`) to at least `alpha`. Pixels outside
    /// the mask are ignored, so callers can draw past its edges.
    pub(crate) fn add(&mut self, x: i32, y: i32, alpha: u8) {
        if let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y))
            && x < self.width
            && y < self.height
        {
            let cell = &mut self.alpha[y * self.width + x];
            *cell = (*cell).max(alpha);
        }
    }

    /// Covers every pixel from (`x0`, `y0`) up to (`x1`, `y1`), excluded.
    pub(crate) fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        self.fill_alpha(x0, y0, x1, y1, 255);
    }

    /// Raises every pixel from (`x0`, `y0`) up to (`x1`, `y1`), excluded, to
    /// at least `alpha`.
    pub(crate) fn fill_alpha(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, alpha: u8) {
        for y in y0.max(0)..y1.min(self.height_i32()) {
            for x in x0.max(0)..x1.min(self.width_i32()) {
                self.add(x, y, alpha);
            }
        }
    }

    /// Covers each pixel in proportion to how much of it `inside` holds,
    /// sampled at `SUB` by `SUB` points, so slanted and curved edges are
    /// smooth. Coordinates are in pixels, with pixel (0, 0) spanning 0.0 to
    /// 1.0 on both axes.
    pub(crate) fn fill_shape(&mut self, inside: impl Fn(f32, f32) -> bool) {
        let step = 1.0 / f32::from(SUB);
        for y in 0..self.height_i32() {
            for x in 0..self.width_i32() {
                let mut hits: u16 = 0;
                for sy in 0..SUB {
                    for sx in 0..SUB {
                        // Small integers convert to f32 exactly.
                        let (px, py) = (x as f32, y as f32);
                        let sample_x = px + (f32::from(sx) + 0.5) * step;
                        let sample_y = py + (f32::from(sy) + 0.5) * step;
                        if inside(sample_x, sample_y) {
                            hits += 1;
                        }
                    }
                }
                if hits > 0 {
                    let alpha = u32::from(hits) * 255 / u32::from(SUB * SUB);
                    self.add(x, y, u8::try_from(alpha).unwrap_or(u8::MAX));
                }
            }
        }
    }

    /// Thickens every stroke to the right by `by` pixels: a faux bold.
    pub(crate) fn embolden(&mut self, by: usize) {
        for row in self.alpha.chunks_mut(self.width.max(1)) {
            for x in (0..row.len()).rev() {
                let left = row[x.saturating_sub(by)..x]
                    .iter()
                    .copied()
                    .max()
                    .unwrap_or(0);
                row[x] = row[x].max(left);
            }
        }
    }

    fn width_i32(&self) -> i32 {
        i32::try_from(self.width).unwrap_or(i32::MAX)
    }

    fn height_i32(&self) -> i32 {
        i32::try_from(self.height).unwrap_or(i32::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_clips_to_the_mask() {
        let mut mask = Mask::new(4, 3);
        mask.fill(-2, 1, 9, 2);
        for x in 0..4 {
            assert_eq!(mask.get(x, 0), 0);
            assert_eq!(mask.get(x, 1), 255);
            assert_eq!(mask.get(x, 2), 0);
        }
    }

    #[test]
    fn add_keeps_the_highest_coverage() {
        let mut mask = Mask::new(2, 1);
        mask.add(0, 0, 200);
        mask.add(0, 0, 100);
        mask.add(-1, 0, 255);
        mask.add(2, 0, 255);
        assert_eq!(mask.alpha, [200, 0]);
    }

    #[test]
    fn fill_shape_covers_in_proportion() {
        let mut mask = Mask::new(2, 1);
        // The left half of the first pixel, and all of nothing else.
        mask.fill_shape(|x, _| x < 0.5);
        assert_eq!(mask.alpha, [127, 0]);
    }

    #[test]
    fn embolden_spreads_right() {
        let mut mask = Mask::new(5, 1);
        mask.add(1, 0, 255);
        mask.embolden(2);
        assert_eq!(mask.alpha, [0, 255, 255, 255, 0]);
    }
}
