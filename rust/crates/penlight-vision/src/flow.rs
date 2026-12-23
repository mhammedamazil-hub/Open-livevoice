//! Corner detection and pyramidal Lucas-Kanade optical flow. Coordinates here are pixels of the
//! tracking image.

use crate::gray::{Gray, Pyramid};
use penlight_core::P2;

const R: usize = 7;
const SIDE: usize = 2 * R + 1;
const AREA: usize = SIDE * SIDE;
/// Template plus a one-pixel border for its gradients.
const WIDE: usize = SIDE + 2;

/// Reads a `side`×`side` window centred on (x, y) with bilinear weights. The caller has checked
/// that it lies inside the image.
fn window(img: &Gray, x: f32, y: f32, side: usize, out: &mut [f32]) {
    let r = (side / 2) as f32;
    let (x0, y0) = (x - r, y - r);
    let (ix, iy) = (x0 as usize, y0 as usize);
    let (fx, fy) = (x0 - ix as f32, y0 - iy as f32);
    let (w00, w01) = ((1.0 - fx) * (1.0 - fy), fx * (1.0 - fy));
    let (w10, w11) = ((1.0 - fx) * fy, fx * fy);
    for row in 0..side {
        let i = (iy + row) * img.w + ix;
        let top = &img.px[i..i + side + 1];
        let bottom = &img.px[i + img.w..i + img.w + side + 1];
        for col in 0..side {
            out[row * side + col] = f32::from(top[col]) * w00
                + f32::from(top[col + 1]) * w01
                + f32::from(bottom[col]) * w10
                + f32::from(bottom[col + 1]) * w11;
        }
    }
}

/// Follows the point `p` of `prev` into `next`, starting the search at `guess`.
pub fn track(prev: &Pyramid, next: &Pyramid, p: P2, guess: P2) -> Option<P2> {
    let top = prev.levels.len() - 1;
    let mut d = (guess - p) * (1.0 / (1 << top) as f32);
    let mut wide = [0f32; WIDE * WIDE];
    let mut now = [0f32; AREA];
    let mut t = [0f32; AREA];
    let mut gx = [0f32; AREA];
    let mut gy = [0f32; AREA];

    for level in (0..=top).rev() {
        let (a, b) = (&prev.levels[level], &next.levels[level]);
        let k = 1.0 / (1 << level) as f32;
        let at = P2::new((p.x + 0.5) * k - 0.5, (p.y + 0.5) * k - 0.5);
        let usable = a.holds(at.x, at.y, R as f32 + 1.0);
        if !usable {
            if level == 0 {
                return None;
            }
            d = d * 2.0;
            continue;
        }

        window(a, at.x, at.y, WIDE, &mut wide);
        let (mut xx, mut xy, mut yy, mut mean) = (0f32, 0f32, 0f32, 0f32);
        for row in 0..SIDE {
            for col in 0..SIDE {
                let c = (row + 1) * WIDE + col + 1;
                let i = row * SIDE + col;
                let (dx, dy) = ((wide[c + 1] - wide[c - 1]) * 0.5, (wide[c + WIDE] - wide[c - WIDE]) * 0.5);
                t[i] = wide[c];
                gx[i] = dx;
                gy[i] = dy;
                mean += wide[c];
                xx += dx * dx;
                xy += dx * dy;
                yy += dy * dy;
            }
        }
        mean /= AREA as f32;
        let det = xx * yy - xy * xy;
        let weakest = ((xx + yy) - ((xx - yy).powi(2) + 4.0 * xy * xy).sqrt()) * 0.5;
        if weakest < 1.5 * AREA as f32 || det <= 0.0 {
            if level == 0 {
                return None;
            }
            d = d * 2.0;
            continue;
        }

        let mut error = f32::MAX;
        for _ in 0..12 {
            let q = at + d;
            if !b.holds(q.x, q.y, R as f32) {
                return None;
            }
            window(b, q.x, q.y, SIDE, &mut now);
            // Comparing against the mean cancels exposure changes.
            let mean_now = now.iter().sum::<f32>() / AREA as f32;
            let (mut bx, mut by, mut abs) = (0f32, 0f32, 0f32);
            for i in 0..AREA {
                let e = (t[i] - mean) - (now[i] - mean_now);
                bx += e * gx[i];
                by += e * gy[i];
                abs += e.abs();
            }
            error = abs / AREA as f32;
            let step = P2::new((yy * bx - xy * by) / det, (xx * by - xy * bx) / det);
            d = d + step;
            if step.length() < 0.02 {
                break;
            }
        }
        if level == 0 && error > 16.0 {
            return None;
        }
        if level > 0 {
            d = d * 2.0;
        }
    }
    Some(p + d)
}

/// New corners, at most one per `cell`×`cell` tile that holds none of `taken`.
pub fn corners(img: &Gray, taken: &[P2], cell: usize) -> Vec<P2> {
    let (w, h) = (img.w, img.h);
    let edge = R + 2;
    if w < 2 * edge + 8 || h < 2 * edge + 8 {
        return vec![];
    }
    let (cols, rows) = (w.div_ceil(cell), h.div_ceil(cell));
    let mut busy = vec![false; cols * rows];
    for p in taken {
        let (cx, cy) = (p.x.max(0.0) as usize / cell, p.y.max(0.0) as usize / cell);
        if cx < cols && cy < rows {
            busy[cy * cols + cx] = true;
        }
    }

    let mut grad = vec![(0i32, 0i32); w * h];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            grad[i] = (
                i32::from(img.px[i + 1]) - i32::from(img.px[i - 1]),
                i32::from(img.px[i + w]) - i32::from(img.px[i - w]),
            );
        }
    }

    let mut best = vec![(0f32, P2::default()); cols * rows];
    for y in (edge..h - edge).step_by(2) {
        for x in (edge..w - edge).step_by(2) {
            let tile = (y / cell) * cols + x / cell;
            if busy[tile] {
                continue;
            }
            let (mut xx, mut xy, mut yy) = (0i32, 0i32, 0i32);
            for row in y - 3..=y + 3 {
                for (dx, dy) in &grad[row * w + x - 3..=row * w + x + 3] {
                    xx += dx * dx;
                    xy += dx * dy;
                    yy += dy * dy;
                }
            }
            let (xx, xy, yy) = (xx as f32, xy as f32, yy as f32);
            let score = ((xx + yy) - ((xx - yy).powi(2) + 4.0 * xy * xy).sqrt()) * 0.5;
            if score > best[tile].0 {
                best[tile] = (score, P2::new(x as f32, y as f32));
            }
        }
    }
    let strongest = best.iter().map(|b| b.0).fold(0.0, f32::max);
    let floor = (strongest * 0.01).max(49.0 * 14.0);
    best.into_iter().filter(|b| b.0 > floor).map(|b| b.1).collect()
}
