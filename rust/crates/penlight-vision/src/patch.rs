//! A small picture of the marked object, used to find it again after it has been out of view.

use crate::gray::Gray;
use penlight_core::{Area, Sim2, P2};

const N: usize = 21;

#[derive(Debug, Clone)]
pub struct Patch {
    center: P2,
    step: f32,
    /// Brightness with mean 0 and length 1, so comparing is a dot product.
    px: Vec<f32>,
}

fn normalise(px: &mut [f32]) -> bool {
    let mean = px.iter().sum::<f32>() / px.len() as f32;
    px.iter_mut().for_each(|p| *p -= mean);
    let length = px.iter().map(|p| p * p).sum::<f32>().sqrt();
    px.iter_mut().for_each(|p| *p /= length.max(1e-6));
    // Below about 5 grey levels of contrast there is nothing to recognise.
    length > 5.0 * N as f32
}

impl Patch {
    pub fn cut(img: &Gray, area: &Area) -> Option<Self> {
        let size = area.size();
        let half = (size.x.max(size.y) * 0.65).clamp(0.06, 0.22);
        let mut patch = Self { center: area.center(), step: 2.0 * half / (N - 1) as f32, px: vec![] };
        let mut px = patch.read(img, &Sim2::IDENTITY);
        normalise(&mut px).then(|| {
            patch.px = px;
            patch
        })
    }

    fn read(&self, img: &Gray, pose: &Sim2) -> Vec<f32> {
        let h = img.h as f32;
        let r = (N / 2) as f32;
        (0..N * N)
            .map(|i| {
                let (col, row) = ((i % N) as f32 - r, (i / N) as f32 - r);
                let p = pose.apply(self.center + P2::new(col, row) * self.step);
                img.sample(p.x * h - 0.5, p.y * h - 0.5)
            })
            .collect()
    }

    fn score(&self, img: &Gray, pose: &Sim2) -> f32 {
        let mut px = self.read(img, pose);
        if !normalise(&mut px) {
            return 0.0;
        }
        px.iter().zip(&self.px).map(|(a, b)| a * b).sum()
    }

    /// Looks around `pose` and returns the corrected pose if the object is there.
    pub fn find(&self, img: &Gray, pose: &Sim2) -> Option<Sim2> {
        let mut best = (f32::MIN, *pose);
        let mut step = 0.02;
        for reach in [8i32, 2, 2, 2] {
            let from = best.1;
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    let mut p = from;
                    p.t = p.t + P2::new(dx as f32, dy as f32) * step;
                    let s = self.score(img, &p);
                    if s > best.0 {
                        best = (s, p);
                    }
                }
            }
            step *= 0.45;
        }
        (best.0 > 0.75).then_some(best.1)
    }
}
