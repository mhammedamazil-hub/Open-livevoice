//! Finds the movement most point pairs agree on, ignoring the ones that do not.

use penlight_core::{Sim2, P2};

#[derive(Debug, Clone, Copy)]
pub struct Fit {
    pub motion: Sim2,
    pub agree: usize,
    pub total: usize,
}

/// Exact movement that carries two points onto two others.
fn from_two(a: (P2, P2), b: (P2, P2)) -> Option<Sim2> {
    let (u, v) = (b.0 - a.0, b.1 - a.1);
    let n = u.x * u.x + u.y * u.y;
    if n < 1e-6 {
        return None;
    }
    let m = Sim2 { a: (u.x * v.x + u.y * v.y) / n, b: (u.x * v.y - u.y * v.x) / n, t: P2::default() };
    Some(Sim2 { t: a.1 - m.apply(a.0), ..m })
}

/// Best movement for all pairs, in the least-squares sense.
fn from_many<'a>(pairs: impl Iterator<Item = &'a (P2, P2)> + Clone) -> Option<Sim2> {
    let n = pairs.clone().count() as f32;
    if n < 2.0 {
        return None;
    }
    let (ca, cb) = pairs.clone().fold((P2::default(), P2::default()), |(a, b), p| (a + p.0, b + p.1));
    let (ca, cb) = (ca * (1.0 / n), cb * (1.0 / n));
    let (mut dot, mut cross, mut norm) = (0f32, 0f32, 0f32);
    for (a, b) in pairs {
        let (u, v) = (*a - ca, *b - cb);
        dot += u.x * v.x + u.y * v.y;
        cross += u.x * v.y - u.y * v.x;
        norm += u.x * u.x + u.y * u.y;
    }
    if norm < 1e-7 {
        return None;
    }
    let m = Sim2 { a: dot / norm, b: cross / norm, t: P2::default() };
    Some(Sim2 { t: cb - m.apply(ca), ..m })
}

/// RANSAC over point pairs `(then, now)`. `tolerance` is the largest miss that still counts as
/// agreeing. Deterministic: the same pairs always give the same answer.
pub fn fit(pairs: &[(P2, P2)], tolerance: f32) -> Option<Fit> {
    let n = pairs.len();
    if n < 4 {
        return None;
    }
    let count = |m: &Sim2| pairs.iter().filter(|(a, b)| m.apply(*a).dist(*b) < tolerance).count();
    let mut seed = 0x9E37_79B9u32 ^ n as u32;
    let mut pick = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % n
    };
    let mut best: Option<(usize, Sim2)> = None;
    for _ in 0..90 {
        let (i, j) = (pick(), pick());
        if i == j {
            continue;
        }
        let Some(m) = from_two(pairs[i], pairs[j]) else { continue };
        if !(0.6..1.7).contains(&m.scale()) && n > 8 && best.is_some() {
            continue; // an implausible zoom between two samples is almost always a bad pair
        }
        let agree = count(&m);
        if best.is_none_or(|(b, _)| agree > b) {
            best = Some((agree, m));
            if agree * 20 > n * 19 {
                break;
            }
        }
    }
    let (_, mut motion) = best?;
    for _ in 0..2 {
        let near = pairs.iter().filter(|(a, b)| motion.apply(*a).dist(*b) < tolerance);
        if let Some(better) = from_many(near) {
            motion = better;
        }
    }
    Some(Fit { motion, agree: count(&motion), total: n })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_movement_despite_a_third_of_bad_pairs() {
        let (s, c) = 0.12f32.sin_cos();
        let truth = Sim2 { a: 1.08 * c, b: 1.08 * s, t: P2::new(0.05, -0.03) };
        let pairs: Vec<_> = (0..60)
            .map(|i| {
                let p = P2::new((i * 37 % 100) as f32 / 60.0, (i * 53 % 97) as f32 / 97.0);
                let mut q = truth.apply(p);
                if i % 3 == 0 {
                    q = q + P2::new(0.2, 0.15 * (i % 5) as f32);
                }
                (p, q)
            })
            .collect();
        let f = fit(&pairs, 0.01).unwrap();
        assert_eq!(f.agree, 40);
        let p = P2::new(0.8, 0.5);
        assert!(f.motion.apply(p).dist(truth.apply(p)) < 1e-3);
    }

    #[test]
    fn too_few_pairs_is_no_answer() {
        assert!(fit(&[(P2::default(), P2::default()); 3], 0.01).is_none());
        assert!(fit(&[(P2::default(), P2::default()); 9], 0.01).is_none(), "all on one spot");
    }
}
