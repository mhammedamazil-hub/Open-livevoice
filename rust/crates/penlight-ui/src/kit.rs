//! The parts the screen is made of. The look comes from a real penlight: a barrel of white
//! enamel with a few things printed on it, and one switch.

use crate::ink::{self, Icon};
use crate::logo;
use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::*;
use std::sync::Arc;

const fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

pub const ENAMEL: Color32 = rgb(logo::ENAMEL);
/// Enamel in the shade: tracks, pressed parts, the ground behind the barrel.
pub const SHADE: Color32 = Color32::from_rgb(0xDC, 0xE1, 0xDC);
pub const PRINT: Color32 = Color32::from_rgb(0x17, 0x1C, 0x1F);
/// Second-level print. 5.9 to 1 on enamel.
pub const FAINT: Color32 = Color32::from_rgb(0x55, 0x5F, 0x64);
pub const SLATE: Color32 = rgb(logo::SLATE);
pub const BEAM: Color32 = rgb(logo::BEAM);
pub const ALERT: Color32 = Color32::from_rgb(0xC8, 0x34, 0x28);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Semibold,
    Bold,
}

pub fn install_fonts(ctx: &Context) {
    let mut f = FontDefinitions::empty();
    for (name, bytes) in [
        ("regular", &include_bytes!("../assets/atkinson-regular.ttf")[..]),
        ("semibold", &include_bytes!("../assets/atkinson-semibold.ttf")[..]),
        ("bold", &include_bytes!("../assets/atkinson-bold.ttf")[..]),
    ] {
        f.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
        f.families.insert(FontFamily::Name(name.into()), vec![name.into()]);
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        f.families.insert(family, vec!["regular".into()]);
    }
    ctx.set_fonts(f);
}

pub fn font(size: f32, w: Weight) -> FontId {
    let name = match w {
        Weight::Regular => "regular",
        Weight::Semibold => "semibold",
        Weight::Bold => "bold",
    };
    FontId::new(size, FontFamily::Name(name.into()))
}

pub struct Text<'a> {
    pub text: &'a str,
    pub size: f32,
    pub weight: Weight,
    pub color: Color32,
    /// Line height as a multiple of the size.
    pub leading: f32,
    pub width: f32,
    pub rows: usize,
}

impl<'a> Text<'a> {
    pub fn new(text: &'a str, size: f32, weight: Weight, color: Color32) -> Self {
        Self { text, size, weight, color, leading: 1.35, width: f32::INFINITY, rows: usize::MAX }
    }
    pub fn wrap(mut self, width: f32) -> Self {
        self.width = width;
        self
    }
    pub fn leading(mut self, k: f32) -> Self {
        self.leading = k;
        self
    }
    pub fn one_row(mut self, width: f32) -> Self {
        (self.width, self.rows) = (width, 1);
        self
    }
    pub fn layout(self, p: &Painter) -> Arc<Galley> {
        let mut job = LayoutJob::default();
        job.append(
            self.text,
            0.0,
            TextFormat {
                font_id: font(self.size, self.weight),
                line_height: Some(self.size * self.leading),
                extra_letter_spacing: if self.size > 26.0 { -self.size * 0.016 } else { 0.0 },
                color: self.color,
                ..TextFormat::default()
            },
        );
        job.wrap = TextWrapping { max_width: self.width, max_rows: self.rows, ..TextWrapping::default() };
        p.layout_job(job)
    }
    /// Paints with the top left corner at `at` and returns the space it took.
    pub fn at(self, p: &Painter, at: Pos2) -> Rect {
        let color = self.color;
        let g = self.layout(p);
        let r = Rect::from_min_size(at, g.size());
        p.galley(at, g, color);
        r
    }
    pub fn centered(self, p: &Painter, c: Pos2) -> Rect {
        let color = self.color;
        let g = self.layout(p);
        let r = Rect::from_center_size(c, g.size());
        p.galley(r.min, g, color);
        r
    }
}

pub fn paint(p: &Painter, draw: impl FnOnce(&mut Mesh)) {
    let mut m = Mesh::default();
    draw(&mut m);
    p.add(Shape::mesh(m));
}

pub fn icon(p: &Painter, i: Icon, c: Pos2, size: f32, color: Color32, struck: Option<Color32>) {
    paint(p, |m| ink::icon(m, i, c, size, color, struck));
}

/// White enamel with a soft shadow, the one surface everything sits on.
pub fn enamel(p: &Painter, r: Rect, radius: f32) {
    let round = CornerRadius::same(radius.min(120.0) as u8);
    let shadow = Shadow { offset: [0, 5], blur: 30, spread: 0, color: Color32::from_black_alpha(42) };
    p.add(shadow.as_shape(r, round));
    p.rect_filled(r, round, ENAMEL);
    p.rect_stroke(r, round, Stroke::new(1.0, Color32::from_black_alpha(20)), StrokeKind::Inside);
}

/// Hover, press, keyboard focus and a name for screen readers, all in one place.
pub fn touch(ui: &Ui, id: &str, r: Rect, name: &str, on: Option<bool>) -> Response {
    let role = if on.is_some() { accesskit::Role::Switch } else { accesskit::Role::Button };
    let resp = ui.interact(r, ui.scope_id().with(id), Sense::click());
    resp.widget_info(|| match on {
        Some(on) => WidgetInfo::selected(role, true, on, name),
        None => WidgetInfo::labeled(role, true, name),
    });
    if resp.has_focus() {
        let radius = CornerRadius::same((r.height() / 2.0 + 3.0).min(120.0) as u8);
        let edge = Stroke::new(2.0, Color32::from_rgb(0x1F, 0x6F, 0xEB));
        ui.painter().rect_stroke(r.expand(3.0), radius, edge, StrokeKind::Outside);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// A round button printed on the enamel. `lit` fills it with light.
pub fn button(ui: &Ui, c: Pos2, d: f32, i: Icon, name: &str, lit: bool, struck: bool) -> Response {
    let r = Rect::from_center_size(c, Vec2::splat(d));
    let resp = touch(ui, name, r, name, None);
    let ctx = ui.ctx();
    let glow = ctx.animate_bool_with_time(resp.id.with("lit"), lit, 0.16);
    let over = ctx.animate_bool_with_time(resp.id.with("over"), resp.hovered(), 0.10);
    let press = if resp.is_pointer_button_down_on() { 0.94 } else { 1.0 };
    let ground = mix(mix(ENAMEL, SHADE, over), BEAM, glow);
    let p = ui.painter();
    if over > 0.0 || glow > 0.0 {
        paint(p, |m| ink::disc(m, c, d / 2.0 * press, ground));
    }
    let color = if struck { ALERT } else { PRINT };
    icon(p, i, c, 25.0 * press, color, struck.then_some(ground));
    resp.on_hover_text(name)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}

/// The switch: a lens that slides across a track and lights it.
pub fn slide(p: &Painter, r: Rect, on: f32, ready: f32) {
    let radius = r.height() / 2.0;
    p.rect_filled(r, CornerRadius::same(radius as u8), mix(SHADE, BEAM, on * ready));
    let inset = radius * 0.17;
    let knob = radius - inset;
    let c = pos2(lerp(r.left() + radius..=r.right() - radius, on), r.center().y);
    paint(p, |m| {
        ink::disc(m, c, knob, PRINT);
        ink::disc(m, c, knob * 0.40, mix(Color32::from_rgb(0x5B, 0x66, 0x6B), BEAM, on * ready));
    });
}

/// A row in the settings: a name, a line about it, and a switch.
pub fn switch_row(ui: &mut Ui, name: &str, about: &str, on: &mut bool) -> bool {
    let width = ui.available_width();
    let p = ui.painter().clone();
    let at = ui.cursor().min;
    let text_width = width - 74.0;
    let title = Text::new(name, 17.0, Weight::Semibold, PRINT).wrap(text_width).at(&p, at);
    let mut bottom = title.bottom();
    if !about.is_empty() {
        let about = Text::new(about, 14.5, Weight::Regular, FAINT).wrap(text_width);
        bottom = about.at(&p, pos2(at.x, title.bottom() + 1.0)).bottom();
    }
    let row = Rect::from_min_max(at, pos2(at.x + width, bottom.max(at.y + 32.0)));
    ui.allocate_rect(row, Sense::hover());
    let track = Rect::from_min_size(pos2(row.right() - 54.0, at.y), vec2(54.0, 30.0));
    let resp = touch(ui, name, track, name, Some(*on));
    // The words belong to the switch: tapping them works too.
    let words = Rect::from_min_max(row.min, pos2(track.left(), row.bottom()));
    let on_words = ui.interact(words, resp.id.with("words"), Sense::click());
    let changed = resp.clicked() || on_words.clicked();
    if changed {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool_with_time(resp.id.with("t"), *on, 0.14);
    slide(&p, track, t, 1.0);
    changed
}

/// A quiet button with words on it.
pub fn word_button(ui: &mut Ui, words: &str, color: Color32) -> Response {
    let g = Text::new(words, 15.5, Weight::Semibold, color).layout(ui.painter());
    let (r, _) = ui.allocate_exact_size(g.size() + vec2(26.0, 14.0), Sense::hover());
    let resp = touch(ui, words, r, words, None);
    let ground = if resp.hovered() { mix(SHADE, PRINT, 0.10) } else { SHADE };
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same((r.height() / 2.0) as u8), ground);
    p.galley(r.center() - g.size() / 2.0, g, color);
    resp
}

/// A row of choices. Returns the one just picked.
pub fn choices<T: PartialEq + Clone>(ui: &mut Ui, all: &[(T, String)], now: &T) -> Option<T> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(7.0, 7.0);
        for (value, words) in all {
            let active = value == now;
            let color = if active { ENAMEL } else { PRINT };
            let g = Text::new(words, 15.0, Weight::Semibold, color).one_row(300.0).layout(ui.painter());
            let (r, _) = ui.allocate_exact_size(g.size() + vec2(26.0, 13.0), Sense::hover());
            let resp = touch(ui, words, r, words, Some(active));
            let ground = match (active, resp.hovered()) {
                (true, _) => PRINT,
                (false, true) => mix(SHADE, PRINT, 0.10),
                _ => SHADE,
            };
            let p = ui.painter();
            p.rect_filled(r, CornerRadius::same((r.height() / 2.0) as u8), ground);
            p.galley(r.center() - g.size() / 2.0, g, color);
            if resp.clicked() && !active {
                picked = Some(value.clone());
            }
        }
    });
    picked
}

/// The gauge printed on the barrel, like the pupil gauge on a doctor's penlight. Dots fill from
/// the small end: dark while it hears you, lit while it talks.
pub struct Gauge {
    pub heard: f32,
    pub said: f32,
    /// A single dot runs along while it thinks.
    pub runner: Option<f32>,
    pub muted: bool,
}

pub fn gauge(p: &Painter, r: Rect, g: &Gauge) {
    const N: usize = 8;
    let sizes: Vec<f32> = (0..N).map(|i| 1.0 + i as f32 * 0.36).collect();
    let gap = 1.05;
    let units: f32 = sizes.iter().sum::<f32>() + gap * (N - 1) as f32;
    let k = (r.width() / units).min(r.height() / sizes[N - 1]);
    let mut x = r.center().x - units * k / 2.0;
    let (level, fill) = if g.said > g.heard { (g.said, BEAM) } else { (g.heard, PRINT) };
    let line = (k * 0.20).clamp(1.2, 5.0);
    let edge = if g.muted { mix(ENAMEL, PRINT, 0.28) } else { mix(ENAMEL, PRINT, 0.62) };
    paint(p, |m| {
        for (i, s) in sizes.iter().enumerate() {
            let radius = s * k / 2.0;
            let c = pos2(x + radius, r.center().y);
            x += (s + gap) * k;
            let mut full = (level * (N as f32 + 0.5) - i as f32).clamp(0.0, 1.0);
            let mut color = fill;
            if let Some(t) = g.runner {
                let d = (t * (N as f32 + 2.0) - 1.0 - i as f32).abs();
                full = (1.0 - d * 0.8).clamp(0.0, 1.0);
                color = BEAM;
            }
            ink::disc(m, c, radius, if full > 0.02 { mix(edge, PRINT, full) } else { edge });
            ink::disc(m, c, (radius - line).max(0.4), mix(ENAMEL, color, full));
        }
    });
}
