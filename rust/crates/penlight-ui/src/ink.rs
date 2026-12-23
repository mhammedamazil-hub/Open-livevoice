//! The hand behind everything drawn: the logo, the icons and the AI's marks are all strokes with
//! round ends, made here.

use eframe::egui::{pos2, vec2, Color32, Mesh, Pos2, Vec2};
use penlight_core::{Area, MarkKind, P2};
use std::f32::consts::{PI, TAU};

/// Edge softness in points.
const SOFT: f32 = 0.9;

pub fn disc(mesh: &mut Mesh, c: Pos2, r: f32, color: Color32) {
    fan(mesh, c, r, 0.0, TAU, color);
}

/// A slice of a disc with a soft rim.
fn fan(mesh: &mut Mesh, c: Pos2, r: f32, from: f32, sweep: f32, color: Color32) {
    let n = ((r * 1.6) as usize).clamp(8, 48);
    let base = mesh.vertices.len() as u32;
    mesh.colored_vertex(c, color);
    for i in 0..=n {
        let d = Vec2::angled(from + sweep * i as f32 / n as f32);
        mesh.colored_vertex(c + d * (r - SOFT / 2.0).max(0.0), color);
        mesh.colored_vertex(c + d * (r + SOFT / 2.0), Color32::TRANSPARENT);
        if i > 0 {
            let (a, b) = (base + 2 * i as u32 - 1, base + 2 * i as u32 + 1);
            mesh.add_triangle(base, a, b);
            mesh.add_triangle(a, a + 1, b);
            mesh.add_triangle(b, a + 1, b + 1);
        }
    }
}

/// One smooth stroke. `half` gives half its width at 0..=1 of its length.
pub fn ribbon(mesh: &mut Mesh, points: &[Pos2], half: impl Fn(f32) -> f32, color: Color32) {
    let mut p: Vec<Pos2> = Vec::with_capacity(points.len());
    for q in points {
        if p.last().is_none_or(|l| l.distance(*q) > 0.05) {
            p.push(*q);
        }
    }
    let Some(&first) = p.first() else { return };
    let n = p.len();
    if n == 1 {
        return disc(mesh, first, half(0.5), color);
    }
    let total: f32 = p.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut run = 0.0;
    let base = mesh.vertices.len() as u32;
    for i in 0..n {
        if i > 0 {
            run += p[i - 1].distance(p[i]);
        }
        let dir = (p[(i + 1).min(n - 1)] - p[i.saturating_sub(1)]).normalized();
        let side = vec2(-dir.y, dir.x);
        let h = half(run / total);
        let (body, rim) = ((h - SOFT / 2.0).max(0.0), h + SOFT / 2.0);
        mesh.colored_vertex(p[i] + side * rim, Color32::TRANSPARENT);
        mesh.colored_vertex(p[i] + side * body, color);
        mesh.colored_vertex(p[i] - side * body, color);
        mesh.colored_vertex(p[i] - side * rim, Color32::TRANSPARENT);
        if i > 0 {
            let (a, b) = (base + 4 * (i as u32 - 1), base + 4 * i as u32);
            for k in 0..3 {
                mesh.add_triangle(a + k, a + k + 1, b + k);
                mesh.add_triangle(a + k + 1, b + k + 1, b + k);
            }
        }
    }
    let start = (p[1] - p[0]).angle();
    let end = (p[n - 1] - p[n - 2]).angle();
    fan(mesh, p[0], half(0.0), start + PI / 2.0, PI, color);
    fan(mesh, p[n - 1], half(1.0), end - PI / 2.0, PI, color);
}

/// A line of even width that may have sharp corners: each side of a corner is its own stroke, so
/// the round ends make a round joint.
pub fn line(mesh: &mut Mesh, points: &[Pos2], width: f32, color: Color32) {
    let half = |_: f32| width / 2.0;
    let mut from = 0;
    for i in 1..points.len().saturating_sub(1) {
        let (a, b) = (points[i] - points[i - 1], points[i + 1] - points[i]);
        if a.length() > 0.01 && b.length() > 0.01 && a.normalized().dot(b.normalized()) < 0.82 {
            ribbon(mesh, &points[from..=i], half, color);
            from = i;
        }
    }
    ribbon(mesh, &points[from..], half, color);
}

/// The first `part` (0..=1) of a path.
pub fn first_part(points: &[Pos2], part: f32) -> Vec<Pos2> {
    let total: f32 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut left = total * part.clamp(0.0, 1.0);
    let mut out: Vec<Pos2> = points.first().copied().into_iter().collect();
    for w in points.windows(2) {
        let d = w[0].distance(w[1]);
        if d >= left {
            out.push(w[0].lerp(w[1], if d > 0.0 { left / d } else { 0.0 }));
            break;
        }
        out.push(w[1]);
        left -= d;
    }
    out
}

/// Samples a cubic curve.
pub fn cubic(a: P2, b: P2, c: P2, d: P2, n: usize) -> Vec<P2> {
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let (ab, bc, cd) = (a.lerp(b, t), b.lerp(c, t), c.lerp(d, t));
            ab.lerp(bc, t).lerp(bc.lerp(cd, t), t)
        })
        .collect()
}

pub fn arc(c: P2, r: P2, from: f32, to: f32, n: usize) -> Vec<P2> {
    (0..=n)
        .map(|i| {
            let a = from + (to - from) * i as f32 / n as f32;
            P2::new(c.x + r.x * a.cos(), c.y + r.y * a.sin())
        })
        .collect()
}

/// A small steady wobble, different for every mark, so that no two rings are the same.
fn wobble(seed: u32, t: f32) -> f32 {
    let s = seed as f32 * 1.7;
    0.012 * (TAU * t + s).sin() + 0.008 * (2.0 * TAU * t + 2.3 * s).sin()
}

/// A ring drawn in one sweep: it comes in from outside, goes all the way round, and its end
/// crosses its beginning and runs on, the way people circle things on paper.
fn ring(area: &Area, seed: u32) -> Vec<P2> {
    let (c, s) = (area.center(), area.size());
    let r = P2::new(s.x * 0.58 + 0.026, s.y * 0.58 + 0.026);
    let start = -2.30 + 0.20 * (seed as f32 * 2.1).sin();
    let sweep = TAU * 1.115;
    // Far enough apart to read as two ends, also around small things.
    let flare = (0.024 / r.x.min(r.y)).clamp(0.16, 0.42);
    (0..=110)
        .map(|i| {
            let t = i as f32 / 110.0;
            let (enter, leave) = ((1.0 - t / 0.12).max(0.0), ((t - 0.87) / 0.13).max(0.0));
            let k = 1.0 + flare * (0.75 * enter * enter + leave * leave) + wobble(seed, t);
            let a = start + sweep * t;
            P2::new(c.x + r.x * k * a.cos(), c.y + r.y * k * a.sin())
        })
        .collect()
}

fn frame(area: &Area, seed: u32) -> Vec<P2> {
    let a = area.grow(0.016);
    let (x0, y0, x1, y1) = (a.min.x, a.min.y, a.max.x, a.max.y);
    let r = ((x1 - x0).min(y1 - y0) * 0.22).min(0.03);
    let turn = |x: f32, y: f32, from: f32| arc(P2::new(x, y), P2::new(r, r), from, from + PI / 2.0, 8);
    let mut p = vec![P2::new(x0 + r * 0.4, y0 - 0.002)];
    p.extend(turn(x1 - r, y0 + r, -PI / 2.0));
    p.extend(turn(x1 - r, y1 - r, 0.0));
    p.extend(turn(x0 + r, y1 - r, PI / 2.0));
    p.push(P2::new(x0 - 0.002, y0 - 0.012));
    let last = p.len() as f32;
    p.iter()
        .enumerate()
        .map(|(i, q)| *q + P2::new(1.0, 1.0) * (wobble(seed, i as f32 / last) * 0.16))
        .collect()
}

/// A smooth curve through all points (Catmull-Rom).
fn smooth(points: &[P2]) -> Vec<P2> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let at = |i: isize| points[i.clamp(0, points.len() as isize - 1) as usize];
    let mut out = vec![points[0]];
    for i in 0..points.len() as isize - 1 {
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        out.extend(cubic(b, b + (c - a) * (1.0 / 6.0), c - (d - b) * (1.0 / 6.0), c, 14).into_iter().skip(1));
    }
    out
}

/// A straight run gets the slight bow a hand gives it.
fn bowed(points: &[P2], bend: f32) -> Vec<P2> {
    match points {
        [a, b] => {
            let d = *b - *a;
            let side = P2::new(-d.y, d.x) * bend;
            cubic(*a, a.lerp(*b, 0.33) + side, a.lerp(*b, 0.67) + side, *b, 24)
        }
        _ => smooth(points),
    }
}

/// The two short strokes of an arrow head at the end of `path`.
fn head(path: &[P2]) -> Vec<P2> {
    let tip = path[path.len() - 1];
    let length: f32 = path.windows(2).map(|w| w[0].dist(w[1])).sum();
    let size = (length * 0.28).clamp(0.028, 0.062);
    // Look a little way back, so that a curved end still points the right way.
    let back = path.iter().rev().copied().find(|p| p.dist(tip) > size * 0.7).unwrap_or(path[0]);
    let d = back - tip;
    let k = size / d.length().max(1e-5);
    let wing = |a: f32| {
        let (s, c) = a.sin_cos();
        tip + P2::new(d.x * c - d.y * s, d.x * s + d.y * c) * k
    };
    vec![wing(0.62), tip, wing(-0.62)]
}

/// The strokes of a mark in the order a hand would draw them, in frame space.
pub fn strokes(kind: MarkKind, area: &Area, points: &[P2], seed: u32) -> Vec<Vec<P2>> {
    let with_head = |p: Vec<P2>| {
        let h = head(&p);
        vec![p, h]
    };
    let (c, s) = (area.center(), area.size());
    match kind {
        MarkKind::Circle => vec![ring(area, seed)],
        MarkKind::Frame => vec![frame(area, seed)],
        MarkKind::Arrow => with_head(bowed(points, 0.10)),
        MarkKind::Line => vec![bowed(points, 0.03)],
        MarkKind::Path => vec![smooth(points)],
        MarkKind::TurnRight | MarkKind::TurnLeft => {
            let r = (s.x.max(s.y) * 0.5 + 0.045).max(0.07);
            let (from, sweep) = (-2.5f32, TAU * 0.76);
            let mut p = arc(c, P2::new(r, r), from, from + sweep, 64);
            if kind == MarkKind::TurnLeft {
                p.iter_mut().for_each(|q| q.x = 2.0 * c.x - q.x);
            }
            with_head(p)
        }
        MarkKind::Check => {
            let k = s.x.max(s.y).clamp(0.09, 0.3);
            let at = |x: f32, y: f32| c + P2::new(x, y) * k;
            vec![vec![at(-0.42, 0.04), at(-0.12, 0.34), at(0.46, -0.36)]]
        }
        MarkKind::Cross => {
            let k = s.x.max(s.y).clamp(0.08, 0.3) * 0.42;
            let at = |x: f32, y: f32| c + P2::new(x, y) * k;
            vec![vec![at(-1.0, -1.0), at(1.0, 1.0)], vec![at(1.0, -1.0), at(-1.0, 1.0)]]
        }
        MarkKind::Dot => vec![ring(&Area::around(c, 0.012), seed)],
        MarkKind::Step(_) => vec![],
    }
}

/// Icons live in a 24×24 box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Mic,
    Pen,
    Camera,
    Flip,
    Sliders,
    Close,
    Paste,
    Out,
}

fn icon_lines(icon: Icon) -> Vec<Vec<P2>> {
    let p = P2::new;
    let round = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        let mut o = vec![p(x0 + r, y0)];
        for (cx, cy, a) in [
            (x1 - r, y0 + r, -PI / 2.0),
            (x1 - r, y1 - r, 0.0),
            (x0 + r, y1 - r, PI / 2.0),
            (x0 + r, y0 + r, PI),
        ] {
            o.extend(arc(p(cx, cy), p(r, r), a, a + PI / 2.0, 8));
        }
        o
    };
    match icon {
        Icon::Mic => vec![
            round(8.8, 2.6, 15.2, 13.6, 3.2),
            arc(p(12.0, 10.6), p(7.0, 7.0), 0.12, PI - 0.12, 20),
            vec![p(12.0, 17.8), p(12.0, 21.2)],
        ],
        Icon::Pen => vec![
            vec![p(4.2, 19.8), p(5.6, 14.9), p(15.6, 4.9), p(19.1, 8.4), p(9.1, 18.4), p(4.2, 19.8)],
            vec![p(13.0, 7.5), p(16.5, 11.0)],
        ],
        Icon::Camera => vec![
            round(2.8, 6.4, 15.4, 17.6, 2.6),
            vec![p(15.4, 10.6), p(21.0, 7.4), p(21.0, 16.6), p(15.4, 13.4)],
        ],
        Icon::Flip => {
            let c = p(12.0, 12.0);
            let r = p(8.0, 8.0);
            vec![
                arc(c, r, PI + 0.25, TAU - 0.35, 20),
                vec![p(15.4, 8.9), p(19.6, 9.3), p(20.2, 5.1)],
                arc(c, r, 0.25, PI - 0.35, 20),
                vec![p(8.6, 15.1), p(4.4, 14.7), p(3.8, 18.9)],
            ]
        }
        Icon::Sliders => vec![
            vec![p(3.6, 8.0), p(11.6, 8.0)],
            arc(p(14.8, 8.0), p(3.0, 3.0), 0.0, TAU, 20),
            vec![p(18.0, 8.0), p(20.4, 8.0)],
            vec![p(3.6, 16.0), p(6.0, 16.0)],
            arc(p(9.2, 16.0), p(3.0, 3.0), 0.0, TAU, 20),
            vec![p(12.4, 16.0), p(20.4, 16.0)],
        ],
        Icon::Close => vec![vec![p(6.0, 6.0), p(18.0, 18.0)], vec![p(18.0, 6.0), p(6.0, 18.0)]],
        Icon::Paste => vec![round(5.0, 4.6, 19.0, 21.0, 2.6), round(9.0, 2.6, 15.0, 6.8, 1.6)],
        Icon::Out => vec![vec![p(7.0, 17.0), p(17.0, 7.0)], vec![p(9.0, 7.0), p(17.0, 7.0), p(17.0, 15.0)]],
    }
}

/// `struck` puts a line through it: the thing is off. `ground` is the colour behind the icon.
pub fn icon(mesh: &mut Mesh, icon: Icon, c: Pos2, size: f32, color: Color32, struck: Option<Color32>) {
    let k = size / 24.0;
    let place = |p: &P2| pos2(c.x + (p.x - 12.0) * k, c.y + (p.y - 12.0) * k);
    let width = 2.1 * k;
    for l in icon_lines(icon) {
        let l: Vec<Pos2> = l.iter().map(place).collect();
        line(mesh, &l, width, color);
    }
    if let Some(ground) = struck {
        let slash = [place(&P2::new(4.2, 3.6)), place(&P2::new(19.8, 20.4))];
        let off = vec2(1.0, -0.93) * width * 0.72;
        line(mesh, &[slash[0] + off, slash[1] + off], width * 1.1, ground);
        line(mesh, &slash, width, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_goes_round_the_whole_thing_and_overshoots() {
        let a = Area::around(P2::new(0.8, 0.4), 0.1);
        let r = ring(&a, 3);
        let reach = |p: &P2| p.dist(a.center());
        assert!(r.iter().all(|p| (0.13..0.18).contains(&reach(p))));
        assert!(reach(&r[0]) > reach(&r[12]) && reach(&r[110]) > reach(&r[96]), "ends flare out");
        let turned: f32 = r
            .windows(2)
            .map(|w| {
                let (u, v) = (w[0] - a.center(), w[1] - a.center());
                (u.x * v.y - u.y * v.x).atan2(u.x * v.x + u.y * v.y)
            })
            .sum();
        assert!(turned > TAU * 1.05);
    }

    #[test]
    fn turning_right_is_clockwise_on_screen() {
        let a = Area::around(P2::new(0.5, 0.5), 0.05);
        let turn = |k| {
            let s = strokes(k, &a, &[], 1);
            assert_eq!(s.len(), 2, "an arc and a head");
            let (u, v) = (s[0][0] - a.center(), s[0][6] - a.center());
            u.x * v.y - u.y * v.x
        };
        // y grows downwards, so a positive cross product is clockwise.
        assert!(turn(MarkKind::TurnRight) > 0.0 && turn(MarkKind::TurnLeft) < 0.0);
    }

    #[test]
    fn an_arrow_head_sits_at_the_tip() {
        let p = [P2::new(0.2, 0.2), P2::new(0.6, 0.5)];
        let s = strokes(MarkKind::Arrow, &Area::around(p[1], 0.01), &p, 1);
        assert!(s[1][1].dist(p[1]) < 1e-5);
        assert!(s[1][0].dist(p[0]) < p[1].dist(p[0]));
    }

    #[test]
    fn part_of_a_path() {
        let p = [pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0)];
        assert_eq!(first_part(&p, 0.75).last(), Some(&pos2(10.0, 5.0)));
        assert_eq!(first_part(&p, 1.0).len(), 3);
    }
}
