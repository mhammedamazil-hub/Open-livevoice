/// 8-bit luminance image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Gray {
    /// Shrinks packed RGB (`stride` 3) or RGBA (`stride` 4) so its longest side is at most `edge`.
    pub fn shrink(w: usize, h: usize, data: &[u8], stride: usize, edge: usize) -> Self {
        assert!(data.len() >= w * h * stride && w > 0 && h > 0);
        let k = (w.max(h) as f32 / edge as f32).max(1.0);
        let (nw, nh) = (((w as f32 / k) as usize).max(1), ((h as f32 / k) as usize).max(1));
        let mut px = Vec::with_capacity(nw * nh);
        let columns: Vec<(usize, usize)> =
            (0..nw).map(|x| (x * w / nw, ((x + 1) * w / nw).max(x * w / nw + 1))).collect();
        for y in 0..nh {
            let (y0, y1) = (y * h / nh, ((y + 1) * h / nh).max(y * h / nh + 1));
            for &(x0, x1) in &columns {
                let mut sum = 0u32;
                for row in y0..y1 {
                    let line = &data[(row * w + x0) * stride..(row * w + x1) * stride];
                    for p in line.chunks_exact(stride) {
                        sum += 77 * u32::from(p[0]) + 150 * u32::from(p[1]) + 29 * u32::from(p[2]);
                    }
                }
                px.push(((sum / ((y1 - y0) * (x1 - x0)) as u32) >> 8) as u8);
            }
        }
        Self { w: nw, h: nh, px }
    }

    /// True when a window of `r` pixels around the point can be sampled.
    pub fn holds(&self, x: f32, y: f32, r: f32) -> bool {
        x >= r && y >= r && x < self.w as f32 - 1.0 - r && y < self.h as f32 - 1.0 - r
    }

    /// Bilinear sample, clamped to the image.
    pub fn sample(&self, x: f32, y: f32) -> f32 {
        let x = x.clamp(0.0, self.w as f32 - 1.001);
        let y = y.clamp(0.0, self.h as f32 - 1.001);
        let (ix, iy) = (x as usize, y as usize);
        let (fx, fy) = (x - ix as f32, y - iy as f32);
        let i = iy * self.w + ix;
        let (x1, y1) = ((ix + 1 < self.w) as usize, (iy + 1 < self.h) as usize * self.w);
        let p = |k: usize| f32::from(self.px[k]);
        (p(i) * (1.0 - fx) + p(i + x1) * fx) * (1.0 - fy)
            + (p(i + y1) * (1.0 - fx) + p(i + y1 + x1) * fx) * fy
    }

    /// Half size, with a small blur so that fine texture does not alias.
    fn half(&self) -> Self {
        let (w, h) = (self.w / 2, self.h / 2);
        let at = |x: isize, y: isize| {
            let x = x.clamp(0, self.w as isize - 1) as usize;
            let y = y.clamp(0, self.h as isize - 1) as usize;
            u32::from(self.px[y * self.w + x])
        };
        // Separable [1 3 3 1] / 8, centred between the two middle samples.
        let mut rows = vec![0u32; w * self.h];
        for y in 0..self.h {
            for x in 0..w {
                let sx = (x * 2) as isize;
                let sy = y as isize;
                rows[y * w + x] = at(sx - 1, sy) + 3 * at(sx, sy) + 3 * at(sx + 1, sy) + at(sx + 2, sy);
            }
        }
        let row = |x: usize, y: isize| rows[y.clamp(0, self.h as isize - 1) as usize * w + x];
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            let sy = (y * 2) as isize;
            for x in 0..w {
                let v = row(x, sy - 1) + 3 * row(x, sy) + 3 * row(x, sy + 1) + row(x, sy + 2);
                px.push(((v + 32) >> 6) as u8);
            }
        }
        Self { w, h, px }
    }

    /// Average absolute difference. Images of different size count as entirely different.
    pub fn difference(&self, o: &Gray) -> f32 {
        if self.px.len() != o.px.len() || self.px.is_empty() {
            return 255.0;
        }
        let sum: u32 = self.px.iter().zip(&o.px).map(|(a, b)| u32::from(a.abs_diff(*b))).sum();
        sum as f32 / self.px.len() as f32
    }
}

/// The same picture at full, half, quarter and eighth size.
#[derive(Debug, Clone)]
pub struct Pyramid {
    pub levels: Vec<Gray>,
}

impl Pyramid {
    pub fn build(base: Gray) -> Self {
        let mut levels = vec![base];
        while levels.len() < 4 {
            let last = &levels[levels.len() - 1];
            if last.w.min(last.h) < 48 {
                break;
            }
            levels.push(last.half());
        }
        Self { levels }
    }

    pub fn base(&self) -> &Gray {
        &self.levels[0]
    }

    pub fn smallest(&self) -> &Gray {
        &self.levels[self.levels.len() - 1]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrink_averages_and_keeps_shape() {
        let data: Vec<u8> = (0..1280 * 720).flat_map(|_| [100u8, 100, 100, 255]).collect();
        let g = Gray::shrink(1280, 720, &data, 4, 320);
        assert_eq!((g.w, g.h), (320, 180));
        assert!(g.px.iter().all(|p| (99..=100).contains(p)));
        let tall = Gray::shrink(720, 1280, &data, 4, 320);
        assert_eq!((tall.w, tall.h), (180, 320));
        let small = Gray::shrink(64, 48, &data, 3, 320);
        assert_eq!((small.w, small.h), (64, 48), "never enlarges");
    }

    #[test]
    fn pyramid_halves_and_keeps_brightness() {
        let p = Pyramid::build(Gray { w: 320, h: 180, px: vec![80; 320 * 180] });
        let sizes: Vec<_> = p.levels.iter().map(|l| (l.w, l.h)).collect();
        assert_eq!(sizes, [(320, 180), (160, 90), (80, 45)]);
        assert!(p.smallest().px.iter().all(|v| *v == 80));
    }

    #[test]
    fn sampling_interpolates_and_survives_the_border() {
        let g = Gray { w: 2, h: 2, px: vec![0, 100, 0, 100] };
        assert!((g.sample(0.5, 0.5) - 50.0).abs() < 0.2);
        assert!(g.sample(-5.0, 9.0) < 1.0);
        assert!(g.sample(9.0, -5.0) > 99.0);
    }
}
