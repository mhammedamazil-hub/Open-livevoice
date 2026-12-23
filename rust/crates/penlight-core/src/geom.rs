//! Geometry in *frame space*: a camera picture is 1.0 tall and `width / height` wide, with the
//! origin at its top left. Using one unit for both axes keeps rotations and circles true.

use std::ops::{Add, Mul, Sub};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct P2 {
    pub x: f32,
    pub y: f32,
}

impl P2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }
    pub fn dist(self, o: P2) -> f32 {
        (self - o).length()
    }
    pub fn lerp(self, o: P2, t: f32) -> P2 {
        self + (o - self) * t
    }
}

impl Add for P2 {
    type Output = P2;
    fn add(self, o: P2) -> P2 {
        P2::new(self.x + o.x, self.y + o.y)
    }
}
impl Sub for P2 {
    type Output = P2;
    fn sub(self, o: P2) -> P2 {
        P2::new(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f32> for P2 {
    type Output = P2;
    fn mul(self, k: f32) -> P2 {
        P2::new(self.x * k, self.y * k)
    }
}

/// Axis-aligned rectangle in frame space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub min: P2,
    pub max: P2,
}

impl Area {
    pub fn around(c: P2, half: f32) -> Self {
        Self { min: P2::new(c.x - half, c.y - half), max: P2::new(c.x + half, c.y + half) }
    }

    /// Smallest area holding every point, or `None` without points.
    pub fn hull(points: &[P2]) -> Option<Self> {
        let first = *points.first()?;
        Some(points.iter().fold(Self { min: first, max: first }, |a, p| Self {
            min: P2::new(a.min.x.min(p.x), a.min.y.min(p.y)),
            max: P2::new(a.max.x.max(p.x), a.max.y.max(p.y)),
        }))
    }

    pub fn center(&self) -> P2 {
        self.min.lerp(self.max, 0.5)
    }
    pub fn size(&self) -> P2 {
        self.max - self.min
    }
    pub fn grow(&self, by: f32) -> Self {
        let d = P2::new(by, by);
        Self { min: self.min - d, max: self.max + d }
    }
    /// Where a line from the centre in direction `d` meets the edge.
    pub fn edge(&self, d: P2) -> P2 {
        let half = self.size() * 0.5;
        let k = (half.x / d.x.abs().max(1e-6)).min(half.y / d.y.abs().max(1e-6));
        self.center() + d * k
    }
    /// The upright area around this one after a movement.
    pub fn moved(&self, m: &Sim2) -> Self {
        let (c, half) = (m.apply(self.center()), self.size() * (0.5 * m.scale()));
        Self { min: c - half, max: c + half }
    }
    pub fn contains(&self, p: P2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }
    pub fn lerp(&self, o: &Area, t: f32) -> Area {
        Area { min: self.min.lerp(o.min, t), max: self.max.lerp(o.max, t) }
    }
}

/// Rotation, uniform scale and shift: `p' = [a -b; b a] p + t`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sim2 {
    pub a: f32,
    pub b: f32,
    pub t: P2,
}

impl Sim2 {
    pub const IDENTITY: Sim2 = Sim2 { a: 1.0, b: 0.0, t: P2::new(0.0, 0.0) };

    pub fn shift(t: P2) -> Self {
        Self { t, ..Self::IDENTITY }
    }

    pub fn apply(&self, p: P2) -> P2 {
        P2::new(self.a * p.x - self.b * p.y + self.t.x, self.b * p.x + self.a * p.y + self.t.y)
    }

    /// This movement first, `next` after it.
    pub fn then(&self, next: &Sim2) -> Sim2 {
        Sim2 {
            a: next.a * self.a - next.b * self.b,
            b: next.b * self.a + next.a * self.b,
            t: next.apply(self.t),
        }
    }

    pub fn inverse(&self) -> Sim2 {
        let d = (self.a * self.a + self.b * self.b).max(1e-9);
        let (a, b) = (self.a / d, -self.b / d);
        Sim2 { a, b, t: P2::new(-(a * self.t.x - b * self.t.y), -(b * self.t.x + a * self.t.y)) }
    }

    pub fn scale(&self) -> f32 {
        self.a.hypot(self.b)
    }

    pub fn blend(&self, o: &Sim2, k: f32) -> Sim2 {
        Sim2 { a: self.a + (o.a - self.a) * k, b: self.b + (o.b - self.b) * k, t: self.t.lerp(o.t, k) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: P2, b: P2) {
        assert!(a.dist(b) < 1e-4, "{a:?} vs {b:?}");
    }

    #[test]
    fn inverse_undoes_and_then_chains() {
        let (s, c) = 0.4f32.sin_cos();
        let m = Sim2 { a: 1.3 * c, b: 1.3 * s, t: P2::new(0.2, -0.1) };
        let n = Sim2 { a: 0.9, b: -0.2, t: P2::new(-0.05, 0.3) };
        let p = P2::new(0.7, 0.45);
        close(m.inverse().apply(m.apply(p)), p);
        close(m.then(&n).apply(p), n.apply(m.apply(p)));
        assert!((m.scale() - 1.3).abs() < 1e-5);
    }

    #[test]
    fn hull_and_grow() {
        let a = Area::hull(&[P2::new(0.4, 0.1), P2::new(0.2, 0.5)]).unwrap();
        assert_eq!((a.min, a.max), (P2::new(0.2, 0.1), P2::new(0.4, 0.5)));
        assert!(a.grow(0.05).contains(P2::new(0.16, 0.08)));
        assert!(Area::hull(&[]).is_none());
    }
}
