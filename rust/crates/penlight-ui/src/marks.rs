//! Paints the AI's marks onto the picture, one after the other, the way a hand would.

use crate::ink;
use crate::kit::{paint, Text, Weight, PRINT};
use crate::video::Cover;
use eframe::egui::*;
use penlight_core::{Area, Ink, MarkKind, P2};
use penlight_vision::Placed;

const DRAW_MS: f32 = 460.0;
/// Marks from the same answer start this far apart.
const NEXT_MS: f32 = 240.0;
const SETTLE_MS: f32 = 260.0;

fn color(ink: Ink) -> Color32 {
    match ink {
        Ink::Yellow => crate::kit::BEAM,
        Ink::Blue => Color32::from_rgb(0x5A, 0xC2, 0xFF),
        Ink::Red => Color32::from_rgb(0xFF, 0x6A, 0x55),
        Ink::Green => Color32::from_rgb(0x5B, 0xDD, 0x8B),
        Ink::White => Color32::from_rgb(0xFA, 0xFB, 0xFA),
    }
}

fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

struct Tag {
    galley: std::sync::Arc<Galley>,
    rect: Rect,
    color: Color32,
    alpha: f32,
}

/// A mark as it looks on the screen right now.
struct Seen<'a> {
    m: &'a Placed,
    lines: Vec<Vec<Pos2>>,
    hull: Rect,
    bounds: Rect,
    color: Color32,
    alpha: f32,
    width: f32,
    age: f32,
    drawn: f32,
}

/// Labels stay inside `free` and off everything in `avoid`.
pub fn paint_marks(
    p: &Painter,
    cover: &Cover,
    marks: &[Placed],
    now: u64,
    free: Rect,
    avoid: &[Rect],
    still: bool,
) {
    // Thick enough to read at arm's length, in proportion to the picture.
    let base = (cover.screen.height().min(cover.screen.width()) * 0.0105).clamp(4.6, 9.0);
    let mut order = 0;
    let mut batch = None;
    let mut seen: Vec<Seen> = vec![];

    for m in marks {
        order = if batch == Some(m.born_ms) { order + 1 } else { 0 };
        batch = Some(m.born_ms);
        let age = now.saturating_sub(m.born_ms) as f32 - order as f32 * NEXT_MS;
        if (age < 0.0 && !still) || now < m.born_ms {
            continue;
        }
        let area = match &m.settled_from {
            Some((at, old)) => old.lerp(&m.mark.area, ease(now.saturating_sub(*at) as f32 / SETTLE_MS)),
            None => m.mark.area,
        };
        let place = |q: P2| cover.place(m.pose.apply(q));
        let hull = Rect::from_points(&[
            place(area.min),
            place(area.max),
            place(P2::new(area.max.x, area.min.y)),
            place(P2::new(area.min.x, area.max.y)),
        ]);
        if m.trust <= 0.02 || !cover.screen.expand(60.0).intersects(hull) {
            continue;
        }
        let lines: Vec<Vec<Pos2>> = ink::strokes(m.mark.kind, &area, &m.mark.points, m.id)
            .iter()
            .map(|s| s.iter().map(|q| place(*q)).collect())
            .collect();
        let width = base * m.pose.scale().clamp(0.75, 1.5);
        let drawn_over =
            lines.iter().flatten().fold(Rect::NOTHING, |r, q| r.union(Rect::from_min_max(*q, *q)));
        let alpha = m.trust.sqrt();
        seen.push(Seen {
            m,
            hull,
            bounds: if lines.is_empty() { hull } else { drawn_over.expand(width / 2.0) },
            lines,
            color: color(m.mark.ink).gamma_multiply(alpha),
            alpha,
            width,
            age,
            drawn: if still { 1.0 } else { ease(age / DRAW_MS) },
        });
    }

    for s in &seen {
        paint(p, |mesh| draw(mesh, &s.lines, s.drawn, s.width, s.color, s.alpha, still));
        if let MarkKind::Step(n) = s.m.mark.kind {
            let (c, r) = (s.hull.center(), 17.0 * s.drawn);
            paint(p, |mesh| {
                ink::disc(mesh, c, r + 2.0, Color32::from_black_alpha((90.0 * s.alpha) as u8));
                ink::disc(mesh, c, r, s.color);
            });
            Text::new(&n.to_string(), 20.0 * s.drawn.max(0.1), Weight::Bold, PRINT).centered(p, c);
        }
    }

    let mut tags: Vec<Tag> = vec![];
    for s in &seen {
        let showing = if still { 1.0 } else { ease((s.age - DRAW_MS * 0.7) / 180.0) };
        let Some(words) = s.m.mark.label.as_ref().filter(|_| showing > 0.0) else { continue };
        let galley = Text::new(words, 17.0, Weight::Semibold, PRINT).leading(1.2).wrap(210.0).layout(p);
        // Beside the tail of an arrow, so that its tip stays clear.
        let tail = s.lines.first().and_then(|l| l.first()).filter(|_| s.m.mark.kind.is_stroke());
        let rect =
            place_tag(galley.size() + vec2(20.0, 11.0), s.bounds, tail.copied(), (free, avoid), &seen, &tags);
        tags.push(Tag { galley, rect, color: s.color, alpha: s.alpha * showing });
    }
    for t in tags {
        let round = CornerRadius::same(9);
        let shadow = Shadow {
            offset: [0, 2],
            blur: 8,
            spread: 0,
            color: Color32::from_black_alpha((95.0 * t.alpha) as u8),
        };
        p.add(shadow.as_shape(t.rect, round));
        p.rect_filled(t.rect, round, t.color.gamma_multiply(t.alpha));
        let at = t.rect.center() - t.galley.size() / 2.0;
        p.add(epaint::TextShape::new(at, t.galley, PRINT).with_opacity_factor(t.alpha));
    }
}

fn draw(m: &mut Mesh, lines: &[Vec<Pos2>], drawn: f32, width: f32, c: Color32, alpha: f32, still: bool) {
    let length = |l: &[Pos2]| l.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>();
    let total: f32 = lines.iter().map(|l| length(l)).sum::<f32>().max(1.0);
    let mut left = total * drawn;
    let mut parts = vec![];
    for l in lines {
        let n = length(l);
        if left <= 0.0 {
            break;
        }
        parts.push(ink::first_part(l, left / n.max(0.01)));
        left -= n;
    }
    // Pressure: lighter where the pen lands and lifts.
    let half = |t: f32| width * 0.5 * (0.74 + 0.34 * (std::f32::consts::PI * t.clamp(0.0, 1.0)).sin());
    let casing = Color32::from_rgba_unmultiplied(12, 16, 18, (120.0 * alpha) as u8);
    for part in &parts {
        stroke(m, part, |t| half(t) + 1.7, casing);
    }
    for part in &parts {
        stroke(m, part, half, c);
    }
    if let (true, Some(tip)) = (drawn < 1.0 && !still, parts.last().and_then(|p| p.last())) {
        ink::disc(m, *tip, width * 1.9, crate::kit::BEAM.gamma_multiply(0.30));
        ink::disc(m, *tip, width * 0.85, Color32::WHITE);
    }
}

/// A stroke that keeps its pressure across sharp corners.
fn stroke(m: &mut Mesh, points: &[Pos2], half: impl Fn(f32) -> f32 + Copy, c: Color32) {
    if points.len() == 3 {
        // Arrow heads and check marks.
        ink::line(m, points, half(0.4) * 2.0, c);
    } else {
        ink::ribbon(m, points, half, c);
    }
}

/// Finds a clear spot near the mark, inside the free part of the screen: off every stroke and
/// every other label, and no further away than it has to be.
fn place_tag(
    size: Vec2,
    own: Rect,
    tail: Option<Pos2>,
    (free, avoid): (Rect, &[Rect]),
    seen: &[Seen],
    taken: &[Tag],
) -> Rect {
    let half = size / 2.0;
    let around = |r: Rect| {
        let (gap, c) = (10.0, r.center());
        let (dx, dy) = (r.width() / 2.0 + half.x + gap, r.height() / 2.0 + half.y + gap);
        [
            vec2(0.0, -dy),
            vec2(0.0, dy),
            vec2(dx, 0.0),
            vec2(-dx, 0.0),
            vec2(dx, -dy),
            vec2(-dx, -dy),
            vec2(dx, dy),
            vec2(-dx, dy),
        ]
        .map(|d| c + d)
    };
    let everything = seen.iter().fold(own, |r, s| r.union(s.bounds));
    let start = tail.unwrap_or(own.center());
    let mut spots =
        tail.map(|t| around(Rect::from_center_size(t, vec2(10.0, 10.0))).to_vec()).unwrap_or_default();
    spots.extend(around(own));
    spots.extend(around(everything));

    let over = |a: Rect, b: Rect| {
        let i = a.intersect(b);
        if i.is_positive() {
            i.area()
        } else {
            0.0
        }
    };
    let cost = |r: &Rect| {
        let strokes =
            seen.iter().flat_map(|s| &s.lines).flatten().filter(|q| r.expand(6.0).contains(**q)).count();
        let labels: f32 = taken.iter().map(|t| &t.rect).chain(avoid).map(|o| over(r.expand(5.0), *o)).sum();
        let inside: f32 = seen.iter().map(|s| over(*r, s.hull)).sum();
        strokes as f32 * 60.0 + labels * 4.0 + inside + r.distance_to_pos(start)
    };
    spots
        .into_iter()
        .map(|c| {
            let c = c.clamp(free.min + half, (free.max - half).max(free.min + half));
            Rect::from_center_size(c, size)
        })
        .min_by(|a, b| cost(a).total_cmp(&cost(b)))
        .expect("there are always candidates")
}

/// Marks for the picture on the first screen, in the same form the AI's marks have.
pub fn example(aspect: f32) -> Vec<Placed> {
    use penlight_core::{Mark, Sim2};
    let at = |x: f32, y: f32| P2::new(x * aspect, y);
    let wheel = Area { min: at(0.456, 0.198), max: at(0.565, 0.243) };
    let mark = |kind, label: Option<&str>, area, points| Mark {
        kind,
        ink: Ink::Yellow,
        label: label.map(str::to_owned),
        target: None,
        area,
        points,
    };
    let turn = vec![at(0.452, 0.150), at(0.512, 0.103), at(0.578, 0.152)];
    [
        mark(MarkKind::Circle, None, wheel, vec![]),
        mark(MarkKind::Arrow, Some("Turn right to close"), Area::hull(&turn).expect("points"), turn),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, mark)| Placed {
        id: 5 + i as u32,
        mark,
        pose: Sim2::IDENTITY,
        trust: 1.0,
        born_ms: 900,
        settled_from: None,
    })
    .collect()
}
