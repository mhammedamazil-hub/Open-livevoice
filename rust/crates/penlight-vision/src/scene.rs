use crate::flow;
use crate::gray::{Gray, Pyramid};
use crate::motion::fit;
use crate::patch::Patch;
use penlight_core::{Area, Mark, Sim2, MAX_MARKS, P2};
use std::collections::VecDeque;
use std::sync::Arc;

/// One corner is followed per tile of this many pixels: about 140 for a 16:9 picture.
const CELL: usize = 20;
/// Pictures the AI may still answer about. At one upload per second this covers slow answers.
const KEYS: usize = 24;

struct Track {
    id: u32,
    /// Frame space.
    p: P2,
}

/// Where every corner was in a picture that went to the AI.
struct Key {
    id: u64,
    at_ms: u64,
    points: Vec<(u32, P2)>,
    image: Arc<Gray>,
    /// Overall camera motion since then.
    to_now: Sim2,
}

struct Anchor {
    id: u32,
    mark: Mark,
    /// Nearby corners, in the coordinates of the mark's own picture.
    refs: Vec<(u32, P2)>,
    to_now: Sim2,
    trust: f32,
    born_ms: u64,
    settled_from: Option<(u64, Area)>,
    patch: Option<Patch>,
}

/// A mark ready to be painted on the current picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub id: u32,
    pub mark: Mark,
    /// Carries the mark's coordinates to the current picture.
    pub pose: Sim2,
    /// 1 while locked onto the object, 0 when it has been lost.
    pub trust: f32,
    pub born_ms: u64,
    /// Set when a better position arrived: when, and where the mark was before.
    pub settled_from: Option<(u64, Area)>,
}

#[derive(Default)]
pub struct Scene {
    prev: Option<Pyramid>,
    tracks: Vec<Track>,
    next_track: u32,
    frame: u64,
    drift: Option<Sim2>,
    keys: VecDeque<Key>,
    next_key: u64,
    anchors: Vec<Anchor>,
    next_mark: u32,
}

fn to_px(p: P2, h: f32) -> P2 {
    P2::new(p.x * h - 0.5, p.y * h - 0.5)
}
fn from_px(p: P2, h: f32) -> P2 {
    P2::new((p.x + 0.5) / h, (p.y + 0.5) / h)
}

/// Corners on the marked object if there are enough of them, otherwise the closest ones.
fn neighbours(points: &[(u32, P2)], area: &Area) -> Vec<(u32, P2)> {
    let inside = area.grow(0.15 * area.size().x.max(area.size().y));
    let mut on_it: Vec<_> = points.iter().copied().filter(|(_, p)| inside.contains(*p)).collect();
    if on_it.len() >= 9 {
        on_it.truncate(48);
        return on_it;
    }
    let c = area.center();
    let reach = 0.3 + 0.5 * area.size().length();
    let mut near: Vec<_> = points.iter().copied().filter(|(_, p)| p.dist(c) < reach).collect();
    near.sort_by(|a, b| a.1.dist(c).total_cmp(&b.1.dist(c)));
    near.truncate(26);
    near
}

impl Anchor {
    /// Moves the mark along with one new picture. `camera` is the overall motion, if known.
    fn follow(&mut self, tracks: &[Track], camera: Option<&Sim2>, img: &Gray, look: bool) {
        let px = 1.0 / img.h as f32;
        let find = |id: u32| tracks.binary_search_by_key(&id, |t| t.id).ok().map(|i| tracks[i].p);
        let ride = camera.map_or(self.to_now, |m| self.to_now.then(m));

        let pairs: Vec<_> =
            self.refs.iter().filter_map(|(id, was)| find(*id).map(|now| (*was, now))).collect();
        let c = self.mark.area.center();
        let locked =
            fit(&pairs, 2.2 * px).filter(|f| f.agree >= 6 && f.agree * 2 >= f.total).map(|f| f.motion);

        let aspect = img.w as f32 / img.h as f32;
        let mut target = locked.unwrap_or(ride);
        let mut held = locked.is_some();
        let at = target.apply(c);
        let in_view = at.x > 0.0 && at.y > 0.0 && at.x < aspect && at.y < 1.0;
        if !held && in_view && look {
            if let Some(found) = self.patch.as_ref().and_then(|p| p.find(img, &ride)) {
                target = found;
                held = true;
                self.refs.clear();
            }
        }

        // Standing still should look still: swallow sub-pixel jitter, follow real movement fully.
        let moved = target.apply(c).dist(self.to_now.apply(c)) / px;
        self.to_now = if moved < 0.8 && held && !self.refs.is_empty() {
            self.to_now.blend(&target, 0.3)
        } else {
            target
        };

        self.trust = match (held, camera.is_some()) {
            (true, _) => (self.trust + 0.25).min(1.0),
            // The camera's own motion still carries it well: keep it clearly visible.
            (false, true) if in_view => (self.trust - 0.02).max(0.85),
            (false, true) => self.trust,
            (false, false) => (self.trust - 0.12).max(0.0),
        };

        // Corners come and go. Tie new ones to the mark while the old ones still agree.
        if held && self.refs.iter().filter(|(id, _)| find(*id).is_some()).count() < 14 {
            let back = self.to_now.inverse();
            let known: Vec<(u32, P2)> = tracks.iter().map(|t| (t.id, back.apply(t.p))).collect();
            self.refs.retain(|(id, _)| find(*id).is_some());
            for n in neighbours(&known, &self.mark.area) {
                if !self.refs.iter().any(|(id, _)| *id == n.0) {
                    self.refs.push(n);
                }
            }
        }
    }
}

impl Scene {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets the picture history and every mark: another camera, or the phone was rotated.
    pub fn reset(&mut self) {
        let (next_track, next_key, next_mark) = (self.next_track, self.next_key, self.next_mark);
        *self = Self { next_track, next_key, next_mark, ..Self::default() };
    }

    /// Feeds the next camera picture.
    pub fn on_frame(&mut self, img: Gray) {
        let changed = self.prev.as_ref().is_some_and(|p| (p.base().w, p.base().h) != (img.w, img.h));
        if changed {
            self.reset();
        }
        let next = Pyramid::build(img);
        self.frame += 1;
        if let Some(prev) = self.prev.take() {
            self.advance(&prev, &next);
        }
        if self.frame % 6 == 1 || self.tracks.len() < 40 {
            let h = next.base().h as f32;
            let taken: Vec<P2> = self.tracks.iter().map(|t| to_px(t.p, h)).collect();
            for c in flow::corners(next.base(), &taken, CELL) {
                self.tracks.push(Track { id: self.next_track, p: from_px(c, h) });
                self.next_track += 1;
            }
        }
        self.prev = Some(next);
    }

    fn advance(&mut self, prev: &Pyramid, next: &Pyramid) {
        let h = next.base().h as f32;
        let drift = self.drift.unwrap_or(Sim2::IDENTITY);
        let mut pairs = Vec::with_capacity(self.tracks.len());
        self.tracks.retain_mut(|t| {
            let p = to_px(t.p, h);
            let guess = to_px(drift.apply(t.p), h);
            let Some(q) = flow::track(prev, next, p, guess) else { return false };
            // Following the corner back must end where it started.
            match flow::track(next, prev, q, q - (guess - p)) {
                Some(back) if back.dist(p) < 0.9 => {}
                _ => return false,
            }
            let now = from_px(q, h);
            pairs.push((t.p, now));
            t.p = now;
            true
        });

        let camera = fit(&pairs, 2.2 / h)
            .filter(|f| f.agree >= 8 && f.agree * 5 >= f.total * 2)
            .map(|f| f.motion)
            // A blank wall has no corners. If the picture did not change, nothing moved.
            .or_else(|| (prev.smallest().difference(next.smallest()) < 2.5).then_some(Sim2::IDENTITY));
        self.drift = camera;
        if let Some(m) = &camera {
            for k in &mut self.keys {
                k.to_now = k.to_now.then(m);
            }
        }
        let look = self.frame.is_multiple_of(3);
        for a in &mut self.anchors {
            a.follow(&self.tracks, camera.as_ref(), next.base(), look);
        }
    }

    /// Remembers the current picture because it is about to be sent to the AI.
    pub fn remember(&mut self, now_ms: u64) -> u64 {
        self.next_key += 1;
        if let Some(prev) = &self.prev {
            self.keys.push_back(Key {
                id: self.next_key,
                at_ms: now_ms,
                points: self.tracks.iter().map(|t| (t.id, t.p)).collect(),
                image: Arc::new(prev.base().clone()),
                to_now: Sim2::IDENTITY,
            });
            while self.keys.len() > KEYS {
                self.keys.pop_front();
            }
        }
        self.next_key
    }

    /// The picture the AI was most likely looking at when it decided to draw: the newest one it
    /// has had time to receive.
    pub fn key_before(&self, now_ms: u64, travel_ms: u64) -> Option<u64> {
        self.keys.iter().rev().find(|k| k.at_ms + travel_ms <= now_ms).or(self.keys.front()).map(|k| k.id)
    }

    /// Adds marks given in the coordinates of picture `key`, already moved to where the object is
    /// now. Returns their ids.
    pub fn place(&mut self, key: Option<u64>, marks: Vec<Mark>, keep: bool, now_ms: u64) -> Vec<u32> {
        if !keep {
            self.anchors.clear();
        }
        let known = key.and_then(|id| self.keys.iter().position(|k| k.id == id));
        if known.is_none() {
            self.remember(now_ms);
        }
        let k = known.map_or(self.keys.back(), |i| self.keys.get(i));
        let mut ids = vec![];
        for mark in marks {
            self.next_mark += 1;
            ids.push(self.next_mark);
            let mut anchor = Anchor {
                id: self.next_mark,
                refs: k.map(|k| neighbours(&k.points, &mark.area)).unwrap_or_default(),
                patch: k.and_then(|k| Patch::cut(&k.image, &mark.area)),
                to_now: k.map_or(Sim2::IDENTITY, |k| k.to_now),
                mark,
                trust: 1.0,
                born_ms: now_ms,
                settled_from: None,
            };
            if let Some(img) = &self.prev {
                anchor.follow(&self.tracks, Some(&Sim2::IDENTITY), img.base(), true);
                anchor.trust = 1.0;
            }
            self.anchors.push(anchor);
        }
        let extra = self.anchors.len().saturating_sub(MAX_MARKS);
        self.anchors.drain(..extra);
        ids
    }

    /// Moves an existing mark to a better position, given in the same picture it came from.
    pub fn settle(&mut self, id: u32, area: Area, now_ms: u64) {
        let Some(a) = self.anchors.iter_mut().find(|a| a.id == id) else { return };
        let old = a.mark.area;
        let (from, to) = (old.center(), area.center());
        // An arrow keeps its tail and moves its tip.
        if let Some(tip) = a.mark.points.last_mut() {
            *tip = *tip + (to - from);
        }
        a.mark.area = area;
        a.settled_from = Some((now_ms, old));
    }

    pub fn clear(&mut self) {
        self.anchors.clear();
    }

    pub fn marks(&self) -> usize {
        self.anchors.len()
    }

    pub fn placed(&self) -> Vec<Placed> {
        self.anchors
            .iter()
            .map(|a| Placed {
                id: a.id,
                mark: a.mark.clone(),
                pose: a.to_now,
                trust: a.trust,
                born_ms: a.born_ms,
                settled_from: a.settled_from,
            })
            .collect()
    }

    /// Corners being followed right now.
    pub fn tracked(&self) -> usize {
        self.tracks.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use penlight_core::{Ink, MarkKind};

    const W: usize = 320;
    const H: usize = 180;

    /// Smooth random texture that can be sampled anywhere, so a moved camera is exact.
    fn texture(x: f32, y: f32) -> f32 {
        fn corner(ix: i32, iy: i32, s: u32) -> f32 {
            let mut n = (ix as u32).wrapping_mul(374_761_393) ^ (iy as u32).wrapping_mul(668_265_263);
            n = (n ^ s ^ (n >> 13)).wrapping_mul(1_274_126_177);
            ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.0
        }
        fn noise(x: f32, y: f32, s: u32) -> f32 {
            let (ix, iy) = (x.floor(), y.floor());
            let ease = |t: f32| t * t * (3.0 - 2.0 * t);
            let (fx, fy) = (ease(x - ix), ease(y - iy));
            let (i, j) = (ix as i32, iy as i32);
            let a = corner(i, j, s) + (corner(i + 1, j, s) - corner(i, j, s)) * fx;
            let b = corner(i, j + 1, s) + (corner(i + 1, j + 1, s) - corner(i, j + 1, s)) * fx;
            a + (b - a) * fy
        }
        20.0 + 110.0 * noise(x * 14.0, y * 14.0, 1) + 90.0 * noise(x * 36.0, y * 36.0, 7)
    }

    /// The picture seen when `world_to_view` moves the scene. `light` changes the exposure.
    fn view(world_to_view: &Sim2, light: f32) -> Gray {
        let back = world_to_view.inverse();
        let px = (0..W * H)
            .map(|i| {
                let p = from_px(P2::new((i % W) as f32, (i / W) as f32), H as f32);
                let q = back.apply(p);
                (texture(q.x, q.y) * light).clamp(0.0, 255.0) as u8
            })
            .collect();
        Gray { w: W, h: H, px }
    }

    /// Turned by `angle` and zoomed by `zoom` about the middle of the picture, then shifted.
    fn camera(angle: f32, zoom: f32, shift: P2) -> Sim2 {
        let c = P2::new(0.89, 0.5);
        let m = Sim2 { a: zoom * angle.cos(), b: zoom * angle.sin(), t: P2::default() };
        Sim2 { t: c + shift - m.apply(c), ..m }
    }

    fn ring(c: P2) -> Mark {
        Mark {
            kind: MarkKind::Circle,
            ink: Ink::Yellow,
            label: None,
            target: None,
            area: Area::around(c, 0.08),
            points: vec![],
        }
    }

    fn miss(s: &Scene, truth: &Sim2, c: P2) -> f32 {
        let placed = s.placed();
        placed[0].pose.apply(c).dist(truth.apply(c)) * H as f32
    }

    #[test]
    fn a_mark_stays_on_its_object_while_the_camera_moves_turns_and_zooms() {
        let mut s = Scene::new();
        let c = P2::new(0.75, 0.45);
        s.on_frame(view(&Sim2::IDENTITY, 1.0));
        let key = s.remember(0);
        s.place(Some(key), vec![ring(c)], false, 0);
        let mut worst = 0f32;
        for i in 1..=90 {
            let t = i as f32 / 90.0;
            let m = camera(0.35 * t, 1.0 + 0.35 * t, P2::new(0.18 * (t * 5.0).sin(), 0.1 * t));
            // Exposure drifts too, as phone cameras do.
            s.on_frame(view(&m, 1.0 - 0.2 * t));
            worst = worst.max(miss(&s, &m, c));
        }
        assert!(worst < 2.0, "drifted {worst:.2} px of a {H} px picture");
        assert_eq!(s.placed()[0].trust, 1.0);
    }

    #[test]
    fn an_answer_that_comes_late_lands_on_the_object_not_where_it_used_to_be() {
        let mut s = Scene::new();
        let c = P2::new(0.6, 0.5);
        s.on_frame(view(&Sim2::IDENTITY, 1.0));
        let key = s.remember(1000);
        let mut m = Sim2::IDENTITY;
        for i in 1..=45 {
            m = camera(0.0, 1.0, P2::new(0.006 * i as f32, 0.0));
            s.on_frame(view(&m, 1.0));
        }
        // One and a half seconds later the model answers about the old picture.
        assert_eq!(s.key_before(2500, 400), Some(key));
        s.place(Some(key), vec![ring(c)], false, 2500);
        assert!(m.apply(c).dist(c) * H as f32 > 40.0, "the object really moved");
        assert!(miss(&s, &m, c) < 1.5, "{}", miss(&s, &m, c));
    }

    #[test]
    fn a_mark_comes_back_after_the_object_left_the_picture() {
        let mut s = Scene::new();
        let c = P2::new(0.4, 0.5);
        s.on_frame(view(&Sim2::IDENTITY, 1.0));
        let key = s.remember(0);
        s.place(Some(key), vec![ring(c)], false, 0);
        let pan = |x: f32| camera(0.0, 1.0, P2::new(x, 0.0));
        for i in 1..=50 {
            s.on_frame(view(&pan(-0.018 * i as f32), 1.0));
        }
        assert!(s.placed()[0].pose.apply(c).x < 0.0, "out of view");
        for i in (0..=50).rev() {
            s.on_frame(view(&pan(-0.018 * i as f32), 1.0));
        }
        for _ in 0..6 {
            s.on_frame(view(&pan(0.0), 1.0));
        }
        assert!(miss(&s, &Sim2::IDENTITY, c) < 2.0, "{}", miss(&s, &Sim2::IDENTITY, c));
        assert!(s.placed()[0].trust > 0.9);
    }

    #[test]
    fn nothing_jitters_when_the_camera_is_still() {
        let mut s = Scene::new();
        let c = P2::new(0.8, 0.4);
        s.on_frame(view(&Sim2::IDENTITY, 1.0));
        let key = s.remember(0);
        s.place(Some(key), vec![ring(c)], false, 0);
        for i in 0..30 {
            s.on_frame(view(&Sim2::IDENTITY, if i % 2 == 0 { 1.0 } else { 0.97 }));
            assert!(miss(&s, &Sim2::IDENTITY, c) < 0.25);
        }
    }

    #[test]
    fn a_blank_wall_holds_marks_and_a_new_view_drops_them() {
        let wall = || Gray { w: W, h: H, px: vec![120; W * H] };
        let mut s = Scene::new();
        s.on_frame(wall());
        s.place(None, vec![ring(P2::new(0.5, 0.5))], false, 0);
        for _ in 0..20 {
            s.on_frame(wall());
        }
        assert!(s.placed()[0].trust >= 0.85);
        // Something completely different every frame: the object is gone.
        for i in 0..20 {
            s.on_frame(view(&camera(0.0, 1.0, P2::new(9.0 * i as f32, 0.0)), 1.0));
        }
        assert_eq!(s.placed()[0].trust, 0.0);
    }

    #[test]
    fn settling_moves_the_tip_and_keeps_limits() {
        let mut s = Scene::new();
        s.on_frame(view(&Sim2::IDENTITY, 1.0));
        let mut arrow = ring(P2::new(0.5, 0.5));
        arrow.kind = MarkKind::Arrow;
        arrow.points = vec![P2::new(0.8, 0.8), P2::new(0.5, 0.5)];
        let id = s.place(None, vec![arrow], false, 0)[0];
        s.settle(id, Area::around(P2::new(0.6, 0.5), 0.05), 10);
        let p = &s.placed()[0];
        assert_eq!(p.mark.points[0], P2::new(0.8, 0.8));
        assert!((p.mark.points[1].x - 0.6).abs() < 1e-5);
        assert!(p.settled_from.is_some());
        for _ in 0..20 {
            s.place(None, vec![ring(P2::new(0.5, 0.5))], true, 0);
        }
        assert_eq!(s.marks(), MAX_MARKS);
        s.on_frame(Gray { w: H, h: W, px: vec![0; W * H] });
        assert_eq!(s.marks(), 0, "rotating the phone starts over");
    }
}
