//! The Penlight logo.
//!
//! The `p` is the idea: its stem is the light, its bowl is a circle drawn around something in one
//! sweep, crossing the stem and running on past it. The rest of the word is lettered with the
//! same round-ended line. Everything is defined here once; the SVG and PNG files come from
//! `cargo run -p penlight-ui --example logo`.
//!
//! Units: lower-case letters stand between y = 0 and y = 100.

use crate::ink::{arc, cubic, line};
use eframe::egui::{pos2, Color32, Mesh, Pos2};
use penlight_core::P2;
use std::f32::consts::PI;

pub const SLATE: [u8; 3] = [0x26, 0x2E, 0x34];
pub const ENAMEL: [u8; 3] = [0xF3, 0xF5, 0xF2];
pub const BEAM: [u8; 3] = [0xFF, 0xCF, 0x2E];

/// Width and height of the word, tail and descenders included.
pub const WORD: (f32, f32) = (749.0, 200.0);
const WORD_ORIGIN: P2 = P2::new(26.0, 50.0);

pub struct Stroke {
    pub points: Vec<P2>,
    pub width: f32,
    /// Drawn with light rather than with the lettering colour.
    pub beam: bool,
}

fn p(x: f32, y: f32) -> P2 {
    P2::new(x, y)
}

fn letter(points: Vec<P2>) -> Stroke {
    Stroke { points, width: 22.0, beam: false }
}

/// Stem and loop, with the stem's centre at x = 11.
fn letter_p(weight: f32) -> Vec<Stroke> {
    let mut sweep = cubic(p(11.0, 26.0), p(28.0, 4.0), p(64.0, 1.0), p(84.0, 20.0), 28);
    sweep.extend(cubic(p(84.0, 20.0), p(106.0, 41.0), p(98.0, 80.0), p(62.0, 88.0), 28).into_iter().skip(1));
    sweep.extend(cubic(p(62.0, 88.0), p(36.0, 94.0), p(6.0, 86.0), p(-16.0, 68.0), 24).into_iter().skip(1));
    vec![
        Stroke { points: vec![p(11.0, 11.0), p(11.0, 139.0)], width: weight, beam: false },
        Stroke { points: sweep, width: weight * 0.88, beam: true },
    ]
}

/// The mark on its own, a little heavier so that it holds up small.
pub fn mark() -> Vec<Stroke> {
    letter_p(25.0)
}

pub fn word() -> Vec<Stroke> {
    let ring = |x: f32| arc(p(x, 50.0), p(39.0, 39.0), 0.0, 2.0 * PI, 56);
    let arch = |x: f32| {
        let mut a = arc(p(x + 34.0, 45.0), p(34.0, 34.0), -PI, 0.0, 30);
        a.push(p(x + 68.0, 89.0));
        a
    };
    let mut w = letter_p(22.0);
    // e
    let mut e = vec![p(127.0, 50.0), p(205.0, 50.0)];
    e.extend(arc(p(166.0, 50.0), p(39.0, 39.0), 0.0, -5.55, 50));
    w.push(letter(e));
    // n
    w.push(letter(vec![p(239.0, 11.0), p(239.0, 89.0)]));
    w.push(letter(arch(239.0)));
    // l
    w.push(letter(vec![p(349.0, -39.0), p(349.0, 89.0)]));
    // i, with its lamp on
    w.push(letter(vec![p(391.0, 11.0), p(391.0, 89.0)]));
    w.push(Stroke { points: vec![p(391.0, -25.0)], width: 28.0, beam: true });
    // g
    w.push(letter(ring(467.0)));
    let mut g = vec![p(506.0, 11.0), p(506.0, 104.0)];
    g.extend(arc(p(471.0, 104.0), p(35.0, 35.0), 0.0, 2.6, 24));
    w.push(letter(g));
    // h
    w.push(letter(vec![p(548.0, -39.0), p(548.0, 89.0)]));
    w.push(letter(arch(548.0)));
    // t
    let mut t = vec![p(672.0, -18.0), p(672.0, 66.0)];
    t.extend(arc(p(695.0, 66.0), p(23.0, 23.0), PI, PI / 2.0, 12));
    t.push(p(703.0, 89.0));
    w.push(letter(t));
    w.push(letter(vec![p(651.0, 11.0), p(700.0, 11.0)]));
    w
}

/// Paints strokes with their y = 0 line at `origin`, `scale` points per unit.
fn paint(mesh: &mut Mesh, strokes: &[Stroke], origin: Pos2, scale: f32, ink: Color32, beam: Color32) {
    for s in strokes {
        let points: Vec<Pos2> =
            s.points.iter().map(|q| pos2(origin.x + q.x * scale, origin.y + q.y * scale)).collect();
        line(mesh, &points, s.width * scale, if s.beam { beam } else { ink });
    }
}

/// The word with its top left corner at `at`, `height` points tall over all.
pub fn paint_word(mesh: &mut Mesh, at: Pos2, height: f32, ink: Color32, beam: Color32) {
    let k = height / WORD.1;
    paint(mesh, &word(), pos2(at.x + WORD_ORIGIN.x * k, at.y + WORD_ORIGIN.y * k), k, ink, beam);
}

/// Where the mark sits in a square icon: scale and offset for a side of 1.
const ICON: (f32, P2) = (0.00425, P2::new(0.343, 0.199));

fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

fn svg_strokes(strokes: &[Stroke], ink: &str, beam: &str) -> String {
    strokes
        .iter()
        .map(|s| {
            let mut d = String::new();
            for (i, q) in s.points.iter().enumerate() {
                d += &format!("{}{:.1} {:.1}", if i == 0 { "M" } else { "L" }, q.x, q.y);
            }
            if s.points.len() == 1 {
                d += "h0.01";
            }
            let colour = if s.beam { beam } else { ink };
            format!(r#"<path d="{d}" stroke="{colour}" stroke-width="{}"/>"#, s.width)
        })
        .collect()
}

const PENS: &str = r#"fill="none" stroke-linecap="round" stroke-linejoin="round""#;

pub fn word_svg(ink: &str, beam: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{} {} {} {}" {PENS}><title>Penlight</title>{}</svg>"#,
        -WORD_ORIGIN.x,
        -WORD_ORIGIN.y,
        WORD.0,
        WORD.1,
        svg_strokes(&word(), ink, beam)
    )
}

/// The app icon. `round` is the corner radius for a side of 512; phones cut their own corners.
pub fn icon_svg(round: f32) -> String {
    let (k, at) = (ICON.0 * 512.0, ICON.1 * 512.0);
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><title>Penlight</title><rect width="512" height="512" rx="{round}" fill="{}"/><g transform="translate({:.1} {:.1}) scale({k:.4})" {PENS}>{}</g></svg>"#,
        hex(SLATE),
        at.x,
        at.y,
        svg_strokes(&mark(), &hex(ENAMEL), &hex(BEAM))
    )
}

/// The app icon as RGBA pixels, for the window and the task bar.
pub fn icon_pixels(side: usize) -> Vec<u8> {
    let strokes = mark();
    let n = side as f32;
    let nearest = |q: P2, s: &Stroke| {
        let to = |a: P2, b: P2| {
            let d = b - a;
            let t =
                (((q.x - a.x) * d.x + (q.y - a.y) * d.y) / (d.x * d.x + d.y * d.y).max(1e-6)).clamp(0.0, 1.0);
            q.dist(a + d * t)
        };
        s.points.windows(2).map(|w| to(w[0], w[1])).fold(f32::MAX, f32::min) - s.width / 2.0
    };
    let mut px = Vec::with_capacity(side * side * 4);
    for i in 0..side * side {
        let at = P2::new((i % side) as f32 + 0.5, (i / side) as f32 + 0.5) * (1.0 / n);
        let mut c = SLATE.map(f32::from);
        let q = (at - ICON.1) * (1.0 / ICON.0);
        for s in &strokes {
            let cover = (0.5 - nearest(q, s) * ICON.0 * n).clamp(0.0, 1.0);
            let to = if s.beam { BEAM } else { ENAMEL };
            c.iter_mut().zip(to).for_each(|(c, t)| *c += (f32::from(t) - *c) * cover);
        }
        let r = 0.225;
        let edge = P2::new(((at.x - 0.5).abs() - 0.5 + r).max(0.0), ((at.y - 0.5).abs() - 0.5 + r).max(0.0));
        let alpha = (0.5 + (r - edge.length()) * n).clamp(0.0, 1.0);
        px.extend([c[0] as u8, c[1] as u8, c[2] as u8, (alpha * 255.0) as u8]);
    }
    px
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_fits_its_box() {
        for s in word() {
            for q in &s.points {
                let (x, y) = (q.x + WORD_ORIGIN.x, q.y + WORD_ORIGIN.y);
                let r = s.width / 2.0;
                assert!(x >= r - 0.6 && x <= WORD.0 - r + 0.6, "x {x}");
                assert!(y >= r - 0.6 && y <= WORD.1 - r + 0.6, "y {y}");
            }
        }
        for s in mark() {
            for q in &s.points {
                let at = *q * ICON.0 + ICON.1;
                assert!((0.14..0.86).contains(&at.x) && (0.14..0.86).contains(&at.y), "{at:?}");
            }
        }
    }

    #[test]
    fn the_icon_has_round_corners_and_both_colours() {
        let px = icon_pixels(64);
        assert_eq!(px.len(), 64 * 64 * 4);
        assert_eq!(px[3], 0, "transparent corner");
        let has = |c: [u8; 3]| px.chunks_exact(4).any(|p| p[..3] == c);
        assert!(has(BEAM) && has(ENAMEL) && has(SLATE));
    }
}
