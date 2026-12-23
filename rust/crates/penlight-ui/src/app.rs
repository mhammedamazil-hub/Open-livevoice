use crate::ink::{self, Icon};
use crate::kit::{self, Gauge, Text, Weight, BEAM, ENAMEL, FAINT, PRINT, SHADE};
use crate::video::{gpu_at_start, gpu_of, Cover, Gpu, Picture, Pool};
use crate::{logo, marks};
use eframe::egui::*;
use penlight_app::{Command, Handle, Info, KeyHome, Options};
use penlight_core::{AppState, Lens, Link, Phase, Settings, Who, P2};
use penlight_rt::now_ms;
use penlight_vision::Placed;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const KEY_PAGE: &str = "https://aistudio.google.com/apikey";
const BARREL: f32 = 72.0;
const SWITCH: Vec2 = vec2(118.0, 56.0);
/// Notices that are not errors leave by themselves.
const NOTICE_S: f64 = 5.5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Showing {
    Nothing,
    Example,
    Camera,
}

pub struct PenlightApp {
    pub(crate) engine: Handle,
    #[cfg(not(target_arch = "wasm32"))]
    _runtime: tokio::runtime::Runtime,
    picture: Result<Picture, String>,
    showing: Showing,
    marks: Vec<Placed>,
    #[cfg(not(target_arch = "wasm32"))]
    seq: u64,
    pool: f32,
    pub(crate) key: String,
    pub(crate) remember: bool,
    pub(crate) pasted: Arc<Mutex<Option<String>>>,
    pub(crate) settings_open: bool,
    pub(crate) changing_key: bool,
    pub(crate) model_names: Option<(String, String)>,
    devices_listed: bool,
    /// Where controls and messages were painted last, so that labels keep clear of them.
    occupied: Vec<Rect>,
    notice_since: Option<(String, f64)>,
    /// The system asks for less motion.
    still: bool,
    /// When the screen's edges and position were checked last, and whether it is kept on.
    #[cfg(any(target_os = "android", target_os = "ios"))]
    phone: (f64, bool),
}

/// `text` up to the word being spoken.
fn spoken_part(text: &str, part: f32) -> &str {
    let n = text.chars().count();
    let goal = (n as f32 * part).ceil() as usize + 4;
    match text.char_indices().skip(goal).find(|(_, c)| c.is_whitespace()) {
        Some((i, _)) => &text[..i],
        None => text,
    }
}

fn status(s: &AppState) -> &'static str {
    match (s.link, s.phase) {
        (Link::Off, _) => "Ready",
        (Link::Connecting, _) => "Connecting",
        (Link::Reconnecting(_), _) => "Reconnecting",
        _ if s.deep => "Looking closer",
        (_, Phase::Idle) => "Muted",
        (_, Phase::Listening) => "Listening",
        (_, Phase::Hearing) => "Hearing you",
        (_, Phase::Thinking) => "Thinking",
        (_, Phase::Speaking) => "Talking",
    }
}

fn load_example() -> Option<(u32, u32, Vec<u8>)> {
    let mut d = jpeg_decoder::Decoder::new(&include_bytes!("../assets/example.jpg")[..]);
    let rgb = d.decode().ok()?;
    let i = d.info()?;
    let px = rgb.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
    Some((i.width.into(), i.height.into(), px))
}

fn prefers_still() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let query = "(prefers-reduced-motion: reduce)";
        web_sys::window().and_then(|w| w.match_media(query).ok()?).is_some_and(|m| m.matches())
    }
    #[cfg(not(target_arch = "wasm32"))]
    false
}

impl PenlightApp {
    pub fn new(cc: &eframe::CreationContext<'_>, options: Options) -> Self {
        let ctx = &cc.egui_ctx;
        kit::install_fonts(ctx);
        ctx.set_theme(Theme::Light);
        ctx.all_styles_mut(|s| {
            for (style, size) in
                [(TextStyle::Body, 15.0), (TextStyle::Button, 15.0), (TextStyle::Small, 13.0)]
            {
                s.text_styles.insert(style, kit::font(size, Weight::Regular));
            }
            s.interaction.tooltip_delay = 0.35;
            s.visuals.override_text_color = Some(PRINT);
            s.visuals.selection.bg_fill = BEAM.gamma_multiply(0.75);
            s.visuals.selection.stroke = Stroke::new(1.0, PRINT);
            s.visuals.text_cursor.stroke = Stroke::new(2.0, PRINT);
            s.visuals.window_fill = ENAMEL;
            s.visuals.window_stroke = Stroke::NONE;
            s.spacing.scroll = style::ScrollStyle::thin();
        });
        let picture = match gpu_at_start(cc) {
            Some(gpu) => Picture::new(gpu),
            None => Err("no graphics".into()),
        };
        let wake = {
            let ctx = ctx.clone();
            Arc::new(move || ctx.request_repaint())
        };
        #[cfg(not(target_arch = "wasm32"))]
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("the system can start threads");
        #[cfg(not(target_arch = "wasm32"))]
        let inside = runtime.enter();
        let engine = penlight_app::start(options, wake);
        #[cfg(not(target_arch = "wasm32"))]
        drop(inside);
        Self {
            engine,
            #[cfg(not(target_arch = "wasm32"))]
            _runtime: runtime,
            picture,
            showing: Showing::Nothing,
            marks: vec![],
            #[cfg(not(target_arch = "wasm32"))]
            seq: 0,
            pool: 0.0,
            key: String::new(),
            remember: false,
            pasted: Arc::default(),
            settings_open: false,
            changing_key: false,
            model_names: None,
            devices_listed: false,
            occupied: vec![],
            notice_since: None,
            still: prefers_still(),
            #[cfg(any(target_os = "android", target_os = "ios"))]
            phone: (0.0, false),
        }
    }

    // ── the picture ────────────────────────────────────────────────────────────────────────

    /// Loads the newest picture. A different kind of picture only appears once the pool of light
    /// has closed on the old one.
    fn load_picture(&mut self, gl: &Gpu, welcome: bool) -> Showing {
        let Ok(picture) = &mut self.picture else { return Showing::Nothing };
        #[cfg(not(target_arch = "wasm32"))]
        let frame = self.engine.view.latest();
        #[cfg(target_arch = "wasm32")]
        let frame = self.engine.view.look();
        let want = match (&frame, welcome) {
            (Some(_), _) => Showing::Camera,
            (None, true) => Showing::Example,
            _ => Showing::Nothing,
        };
        let new = want != self.showing;
        if new && self.showing != Showing::Nothing && want != Showing::Nothing && self.pool > 3.0 {
            return want;
        }
        self.showing = want;
        match frame {
            #[cfg(not(target_arch = "wasm32"))]
            Some(f) if new || f.seq != self.seq => {
                picture.load_rgba(gl, f.w, f.h, &f.rgba);
                self.seq = f.seq;
                self.marks.clone_from(&f.marks);
            }
            #[cfg(target_arch = "wasm32")]
            Some(f) => {
                if new || f.fresh {
                    picture.load_video(gl, f.w, f.h, &f.video);
                }
                self.marks = f.marks;
            }
            #[cfg(not(target_arch = "wasm32"))]
            Some(_) => {}
            None if want == Showing::Example && new => {
                if let Some((w, h, px)) = load_example() {
                    picture.load_rgba(gl, w, h, &px);
                }
                self.marks = marks::example(picture.aspect());
                let now = now_ms();
                self.marks.iter_mut().for_each(|m| m.born_ms += now);
            }
            None if want == Showing::Nothing => {
                picture.clear();
                self.marks.clear();
            }
            None => {}
        }
        want
    }

    fn paint_picture(&mut self, ui: &Ui, screen: Rect, free: Rect, want: Showing, s: &AppState, info: &Info) {
        let Ok(picture) = &self.picture else { return };
        if picture.is_empty() {
            return;
        }
        let ctx = ui.ctx();
        let time = ctx.input(|i| i.time) as f32;
        let example = self.showing == Showing::Example;
        let cover = if example {
            // Beside the words where there is room for that, above them on a phone.
            let beside = screen.width() >= 760.0 && screen.width() > screen.height();
            let (zoom, at) = if beside { (1.36, P2::new(0.69, 0.47)) } else { (1.0, P2::new(0.5, 0.33)) };
            Cover::new(screen, picture.aspect(), false, zoom, P2::new(0.511, 0.30), at)
        } else {
            let middle = P2::new(0.5, 0.5);
            Cover::new(screen, picture.aspect(), info.mirrored, 1.0, middle, middle)
        };

        // A light held in the hand: it is never quite still and leans towards the pointer.
        let small = screen.width().min(screen.height());
        let (mut center, rest) = if example {
            (cover.place(P2::new(0.512 * picture.aspect(), 0.275)), cover.unit * 0.255)
        } else {
            (pos2(screen.center().x, screen.top() + screen.height() * 0.42), small * 0.34)
        };
        if !self.still {
            center += vec2((time * 0.7).sin() * 3.0, (time * 0.93).cos() * 2.4);
            if let Some(m) = ctx.pointer_latest_pos() {
                center += (m - center) * 0.035;
            }
        }
        let goal = match s.link {
            _ if want != self.showing => 0.0,
            Link::Live | Link::Reconnecting(_) => screen.size().length() * 1.15,
            Link::Connecting if !self.still => rest * (0.93 + 0.07 * (time * 5.0).sin()),
            _ => rest,
        };
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let speed = if goal == 0.0 { 16.0 } else { 6.5 };
        self.pool =
            if self.still { goal } else { self.pool + (goal - self.pool) * (1.0 - (-dt * speed).exp()) };

        let p = ui.painter();
        p.add(picture.paint(&cover, Pool { center, radius: self.pool }));
        if want == self.showing && !self.marks.is_empty() {
            marks::paint_marks(p, &cover, &self.marks, now_ms(), free, &self.occupied, self.still);
        }
    }

    // ── first visit: the only thing to provide is a key ────────────────────────────────────

    fn welcome(&mut self, ui: &mut Ui, safe: Rect) {
        let wide = safe.width() >= 760.0;
        let margin = if wide { 52.0 } else { 20.0 };
        let p = ui.painter().clone();
        let at = pos2(safe.left() + margin, safe.top() + if wide { 34.0 } else { 18.0 });
        let height = if wide { 70.0 } else { (safe.height() * 0.066).clamp(42.0, 54.0) };
        kit::paint(&p, |m| logo::paint_word(m, at, height, ENAMEL, BEAM));
        self.occupied
            .push(Rect::from_min_size(at, vec2(logo::WORD.0, logo::WORD.1) * (height / logo::WORD.1)));

        let width = (safe.width() - 2.0 * margin).min(600.0);
        let left = safe.left() + margin;
        let foot = safe.bottom() - if wide { 40.0 } else { 18.0 };

        // From the bottom up: small print, barrel, words.
        let line = foot - 22.0;
        let link = Text::new("Get a free key", 16.0, Weight::Semibold, ENAMEL).at(&p, pos2(left + 6.0, line));
        let link_area = link.union(Rect::from_min_size(link.right_top(), vec2(26.0, link.height())));
        kit::icon(&p, Icon::Out, pos2(link.right() + 13.0, link.center().y + 1.0), 19.0, ENAMEL, None);
        let link = kit::touch(
            ui,
            "key-page",
            link_area.expand2(vec2(6.0, 9.0)),
            "Get a free key from Google AI Studio",
            None,
        );
        if link.hovered() {
            p.hline(link_area.x_range(), link_area.bottom() - 1.0, Stroke::new(1.5, ENAMEL));
        }
        if link.clicked() {
            ui.ctx().open_url(OpenUrl::new_tab(KEY_PAGE));
        }
        let pale = Color32::from_rgb(0xC9, 0xD2, 0xD3);
        if cfg!(target_arch = "wasm32") {
            let track = Rect::from_min_size(pos2(left + width - 50.0, line - 3.0), vec2(48.0, 27.0));
            let words = Text::new("Remember key", 16.0, Weight::Regular, pale).layout(&p);
            p.galley(pos2(track.left() - words.size().x - 10.0, line), words, pale);
            let r = kit::touch(
                ui,
                "remember",
                track.expand2(vec2(4.0, 8.0)),
                "Remember the key in this browser",
                Some(self.remember),
            );
            if r.clicked() {
                self.remember = !self.remember;
            }
            let t = ui.ctx().animate_bool_with_time(r.id, self.remember, 0.14);
            kit::slide(&p, track, t, 1.0);
        } else if wide {
            let place = if cfg!(target_os = "android") {
                "Kept encrypted on this phone"
            } else {
                "Kept in your system's keychain"
            };
            let words = Text::new(place, 16.0, Weight::Regular, pale).layout(&p);
            p.galley(pos2(left + width - words.size().x - 6.0, line), words, pale);
        }

        let barrel = Rect::from_min_size(pos2(left, line - 20.0 - BARREL), vec2(width, BARREL));
        kit::enamel(&p, barrel, BARREL / 2.0);
        let small = width < 345.0;
        let size = vec2(if small { 106.0 } else { SWITCH.x }, SWITCH.y);
        let switch =
            Rect::from_center_size(pos2(barrel.right() - 8.0 - size.x / 2.0, barrel.center().y), size);
        let paste = pos2(switch.left() - if small { 24.0 } else { 30.0 }, barrel.center().y);
        let field = Rect::from_min_max(
            pos2(barrel.left() + if small { 20.0 } else { 28.0 }, barrel.top()),
            pos2(paste.x - if small { 18.0 } else { 26.0 }, barrel.bottom()),
        );
        let edit = self.key_field(ui, field);
        if kit::button(ui, paste, 48.0, Icon::Paste, "Paste", false, false).clicked() {
            edit.request_focus();
            self.paste(ui.ctx());
        }
        let starting = self.engine.state().is_on();
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if (self.big_switch(ui, switch, starting, false) || enter) && !starting {
            if self.key.trim().is_empty() {
                edit.request_focus();
            } else {
                let key = std::mem::take(&mut self.key);
                self.engine.send(Command::SaveKey { key, remember: self.remember, start: true });
            }
        }

        // With the keyboard open there is no room for more.
        if ui.ctx().viewport_rect().bottom() - safe.bottom() > 120.0 {
            return;
        }
        let words = "It answers out loud and draws on the picture. All you add is a Gemini API key.";
        let sub = Text::new(
            words,
            if wide { 19.0 } else { 17.0 },
            Weight::Regular,
            Color32::from_rgb(0xDD, 0xE4, 0xE4),
        );
        let sub = sub.wrap(width.min(470.0)).leading(1.42).layout(&p);
        let title = Text::new(
            "Ask about anything your camera can see.",
            if wide { 50.0 } else { (width / 10.4).min(34.0) },
            Weight::Bold,
            ENAMEL,
        );
        let title = title.wrap(width.min(540.0)).leading(1.08).layout(&p);
        let y = barrel.top() - 26.0 - sub.size().y;
        p.galley(pos2(left + 2.0, y - 12.0 - title.size().y), title, ENAMEL);
        p.galley(pos2(left + 2.0, y), sub, ENAMEL);
    }

    pub(crate) fn key_field(&mut self, ui: &mut Ui, r: Rect) -> Response {
        if let Some(t) = self.pasted.lock().unwrap().take() {
            self.key = t.trim().to_owned();
        }
        let hint = RichText::new("Gemini API key").font(kit::font(18.0, Weight::Regular)).color(FAINT);
        let edit = TextEdit::singleline(&mut self.key)
            .id(Id::unique("gemini-key"))
            .password(true)
            .font(kit::font(18.0, Weight::Regular))
            .text_color(PRINT)
            .hint_text(hint)
            .frame(Frame::NONE)
            .margin(Margin::ZERO)
            .desired_width(r.width())
            .align(Align2::LEFT_CENTER)
            .min_size(vec2(r.width(), r.height().min(44.0)));
        ui.put(r, edit)
    }

    pub(crate) fn paste(&self, ctx: &Context) {
        #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
        ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            let (slot, ctx) = (self.pasted.clone(), ctx.clone());
            penlight_mobile::paste(move |text| {
                *slot.lock().unwrap() = Some(text);
                ctx.request_repaint();
            });
        }
        #[cfg(target_arch = "wasm32")]
        {
            let (slot, ctx) = (self.pasted.clone(), ctx.clone());
            penlight_rt::spawn(async move {
                let Some(w) = web_sys::window() else { return };
                let text = wasm_bindgen_futures::JsFuture::from(w.navigator().clipboard().read_text()).await;
                if let Some(t) = text.ok().and_then(|t| t.as_string()) {
                    *slot.lock().unwrap() = Some(t);
                    ctx.request_repaint();
                }
            });
        }
    }

    // ── the barrel ─────────────────────────────────────────────────────────────────────────

    /// The one switch. Returns true when it was flipped.
    fn big_switch(&self, ui: &Ui, r: Rect, on: bool, live: bool) -> bool {
        let name = if on { "Switch off" } else { "Switch on and talk" };
        let resp = kit::touch(ui, "switch", r, name, Some(on));
        let ctx = ui.ctx();
        let t = ctx.animate_bool_with_time_and_easing(resp.id.with("t"), on, 0.20, emath::easing::cubic_out);
        let ready = ctx.animate_bool_with_time(resp.id.with("ready"), live, 0.25);
        let p = ui.painter();
        kit::slide(p, r, t, 0.45 + 0.55 * ready);
        let words = if live {
            "Live"
        } else if on {
            "Wait"
        } else {
            "Start"
        };
        let half = r.height() / 2.0;
        let x = if on {
            r.left() + (r.width() - half * 1.8) / 2.0 + 3.0
        } else {
            r.right() - (r.width() - half * 1.8) / 2.0 - 3.0
        };
        let show = if on { t } else { 1.0 - t };
        let color = PRINT.gamma_multiply(show);
        Text::new(words, 17.0, Weight::Bold, color).centered(p, pos2(x, r.center().y));
        resp.clicked()
    }

    fn change(&self, info: &Info, f: impl FnOnce(&mut Settings)) {
        let mut s = info.settings.clone();
        f(&mut s);
        self.engine.send(Command::Change(Box::new(s)));
    }

    fn live(&mut self, ui: &mut Ui, screen: Rect, safe: Rect, s: &AppState, info: &Info) {
        let wide = safe.width() >= 760.0;
        let margin = if wide { 26.0 } else { 14.0 };
        let p = ui.painter().clone();
        let has_picture = self.picture.as_ref().is_ok_and(|p| !p.is_empty());
        let time = ui.input(|i| i.time);
        let runner = match (s.link, s.phase) {
            _ if s.deep => Some((time * 0.55).fract() as f32),
            (Link::Connecting | Link::Reconnecting(_), _) | (_, Phase::Thinking) => {
                Some((time * 0.8).fract() as f32)
            }
            _ => None,
        };
        let gauge = Gauge { heard: s.heard, said: s.said, runner, muted: s.muted || !s.is_on() };

        if !has_picture {
            // No camera: the barrel itself, very close up.
            let w = (screen.width() * 0.80).min(980.0);
            let c = pos2(screen.center().x, screen.top() + screen.height() * 0.42);
            kit::gauge(&p, Rect::from_center_size(c, vec2(w, screen.height() * 0.36)), &gauge);
            let words = match s.lens {
                Lens::Starting => "Opening the camera",
                _ => "The camera is off",
            };
            Text::new(words, 17.0, Weight::Semibold, FAINT).centered(&p, c + vec2(0.0, w * 0.115 + 34.0));
        }

        // Name, only while nothing is going on.
        let name = ui.ctx().animate_bool_with_time(Id::unique("name"), !s.is_on(), 0.3);
        if name > 0.0 {
            let ink = if has_picture { ENAMEL } else { PRINT };
            let beam = if has_picture { BEAM } else { Color32::from_rgb(0xE9, 0xAE, 0x00) };
            let at = pos2(safe.left() + margin + 4.0, safe.top() + margin - 4.0);
            let height = if wide { 58.0 } else { 46.0 };
            kit::paint(&p, |m| {
                logo::paint_word(m, at, height, ink.gamma_multiply(name), beam.gamma_multiply(name))
            });
        }

        // Camera and settings, top right.
        let flip = s.lens == Lens::On && info.cameras.len() > 1;
        let n = if flip { 3.0 } else { 2.0 };
        let top = Rect::from_min_size(
            pos2(safe.right() - margin - 48.0 * n - 8.0, safe.top() + margin),
            vec2(48.0 * n + 8.0, 56.0),
        );
        kit::enamel(&p, top, 28.0);
        self.occupied.push(top);
        let slot = |i: f32| pos2(top.right() - 28.0 - 48.0 * i, top.center().y);
        if kit::button(ui, slot(0.0), 46.0, Icon::Sliders, "Settings", false, false).clicked() {
            self.open_settings();
        }
        let lens = s.lens != Lens::Off;
        let words = if lens { "Turn the camera off" } else { "Turn the camera on" };
        if kit::button(ui, slot(1.0), 46.0, Icon::Camera, words, false, !lens).clicked() {
            self.engine.send(Command::Camera(!lens));
        }
        if flip && kit::button(ui, slot(2.0), 46.0, Icon::Flip, "Switch camera", false, false).clicked() {
            self.engine.send(Command::FlipCamera);
        }

        // The barrel.
        let width = (safe.width() - 2.0 * margin).min(580.0);
        let barrel = Rect::from_center_size(
            pos2(safe.center().x, safe.bottom() - margin - BARREL / 2.0),
            vec2(width, BARREL),
        );
        kit::enamel(&p, barrel, BARREL / 2.0);
        let y = barrel.center().y;
        let mic = pos2(barrel.left() + 8.0 + 28.0, y);
        let words = if s.muted { "Unmute (M)" } else { "Mute (M)" };
        if kit::button(ui, mic, 56.0, Icon::Mic, words, false, s.muted).clicked() {
            self.engine.send(Command::Mute(!s.muted));
        }
        let pen = mic + vec2(58.0, 0.0);
        let words = if info.settings.drawing {
            "Stop drawing on the picture (D)"
        } else {
            "Let it draw on the picture (D)"
        };
        if kit::button(ui, pen, 56.0, Icon::Pen, words, info.settings.drawing, false).clicked() {
            self.change(info, |s| s.drawing = !s.drawing);
        }
        let switch = Rect::from_center_size(pos2(barrel.right() - 8.0 - SWITCH.x / 2.0, y), SWITCH);
        if self.big_switch(ui, switch, s.is_on(), s.link == Link::Live) {
            self.engine.send(if s.is_on() { Command::Stop } else { Command::Start });
        }
        let room = Rect::from_x_y_ranges(pen.x + 40.0..=switch.left() - 12.0, barrel.y_range());
        let dots =
            Rect::from_center_size(room.center() - vec2(0.0, 9.0), vec2(room.width().min(150.0), 17.0));
        kit::gauge(&p, dots, &gauge);
        Text::new(status(s), 14.0, Weight::Semibold, FAINT).centered(&p, room.center() + vec2(0.0, 16.0));

        // Above it, from the bottom up.
        let mut above = barrel.top() - 14.0;
        if s.marks > 0 {
            let words = Text::new("Clear marks", 15.0, Weight::Semibold, PRINT).layout(&p);
            let size = vec2(words.size().x + 50.0, 40.0);
            // Beside the barrel where there is room, above it on a phone.
            let beside = safe.right() - margin - barrel.right() > size.x + 12.0;
            let at = if beside {
                pos2(barrel.right() + 12.0, y - 20.0)
            } else {
                pos2(barrel.left(), above - 40.0)
            };
            let chip = Rect::from_min_size(at, size);
            kit::enamel(&p, chip, 20.0);
            let resp = kit::touch(ui, "clear", chip, "Clear marks", None);
            kit::icon(&p, Icon::Close, pos2(chip.left() + 20.0, chip.center().y), 18.0, PRINT, None);
            p.galley(pos2(chip.left() + 34.0, chip.center().y - words.size().y / 2.0), words, PRINT);
            if resp.clicked() {
                self.engine.send(Command::ClearMarks);
            }
            if !beside {
                above = chip.top() - 12.0;
            }
        }
        if !s.is_on() && self.notice_since.is_none() {
            let (ink, faint) =
                if has_picture { (ENAMEL, Color32::from_rgb(0xC9, 0xD2, 0xD3)) } else { (PRINT, FAINT) };
            let words =
                if has_picture { "Point the camera and switch on." } else { "Switch on and start talking." };
            let small = Text::new("Nothing is sent before you do.", 16.0, Weight::Regular, faint);
            let r = small.centered(&p, pos2(safe.center().x, above - 14.0));
            Text::new(words, if wide { 21.0 } else { 18.0 }, Weight::Semibold, ink)
                .centered(&p, pos2(safe.center().x, r.top() - 15.0));
        }
        if info.settings.subtitles {
            let top = self.subtitles(&p, s, safe, above, wide);
            self.occupied.push(Rect::from_x_y_ranges(safe.x_range(), top..=above));
            above = top;
        }
        if let Some(note) = &s.note {
            let w = if wide { 360.0 } else { safe.width() - 2.0 * margin };
            let body =
                Text::new(&note.body, 16.5, Weight::Regular, PRINT).leading(1.46).wrap(w - 48.0).layout(&p);
            let title = Text::new(&note.title, 17.5, Weight::Bold, PRINT).one_row(w - 96.0).layout(&p);
            let size = vec2(w, body.size().y + title.size().y + 50.0);
            let at = if wide {
                pos2(safe.left() + margin, safe.top() + margin + 6.0)
            } else {
                pos2(safe.left() + margin, above - 10.0 - size.y)
            };
            let card = Rect::from_min_size(at, size);
            kit::enamel(&p, card, 24.0);
            self.occupied.push(card);
            p.galley(at + vec2(24.0, 20.0), title.clone(), PRINT);
            p.galley(at + vec2(24.0, 28.0 + title.size().y), body, PRINT);
            if kit::button(
                ui,
                card.right_top() + vec2(-30.0, 31.0),
                40.0,
                Icon::Close,
                "Close the note",
                false,
                false,
            )
            .clicked()
            {
                self.engine.send(Command::CloseNote);
            }
        }
    }

    /// Each line on its own dark strip, as on television: readable over any picture.
    fn subtitles(&self, p: &Painter, s: &AppState, safe: Rect, bottom: f32, wide: bool) -> f32 {
        let Some(c) = &s.caption else { return bottom };
        let speaking = c.who == Who::Penlight && s.phase == Phase::Speaking;
        let text = if speaking { spoken_part(&c.text, s.spoken) } else { &c.text };
        let size = if wide { 23.0 } else { 19.0 };
        let (weight, color) = match c.who {
            Who::Penlight => (Weight::Semibold, ENAMEL),
            Who::User => (Weight::Regular, Color32::from_rgb(0xCF, 0xD8, 0xD8)),
        };
        // Better no subtitle than one full of boxes, when the font lacks a script.
        if !p.ctx().fonts_mut(|f| f.has_glyphs(&kit::font(size, weight), text)) {
            return bottom;
        }
        let width = (safe.width() - 56.0).min(720.0);
        let whole = Text::new(text, size, weight, color).wrap(width).layout(p);
        let rows: Vec<String> =
            whole.rows.iter().map(|r| r.text().trim().to_owned()).filter(|r| !r.is_empty()).collect();
        let mut y = bottom;
        for row in rows.iter().rev().take(2) {
            let g = Text::new(row, size, weight, color).leading(1.2).layout(p);
            let strip = Rect::from_min_size(
                pos2(safe.center().x - g.size().x / 2.0 - 12.0, y - g.size().y - 8.0),
                g.size() + vec2(24.0, 8.0),
            );
            p.rect_filled(
                strip,
                CornerRadius::same(7),
                Color32::from_rgba_unmultiplied(0x12, 0x17, 0x1A, 224),
            );
            p.galley(strip.min + vec2(12.0, 4.0), g, color);
            y = strip.top() - 3.0;
        }
        y - 8.0
    }

    fn notice(&mut self, ui: &mut Ui, safe: Rect, s: &AppState) {
        let Some(n) = &s.notice else {
            self.notice_since = None;
            return;
        };
        let now = ui.input(|i| i.time);
        let since = match &self.notice_since {
            Some((text, since)) if *text == n.text => *since,
            _ => {
                self.notice_since = Some((n.text.clone(), now));
                now
            }
        };
        if !n.error && now - since > NOTICE_S {
            self.engine.send(Command::CloseNotice);
            return;
        }
        let p = ui.painter().clone();
        let to_settings = n.text.contains("Settings") && self.engine.info().key.is_some();
        let extra = if to_settings { 98.0 } else { 0.0 };
        let width = (safe.width() - 28.0).min(560.0);
        let start = if n.error { 44.0 } else { 26.0 };
        let words =
            Text::new(&n.text, 16.0, Weight::Semibold, PRINT).wrap(width - start - 58.0 - extra).layout(&p);
        let size = vec2(words.size().x + start + 58.0 + extra, (words.size().y + 26.0).max(54.0));
        let t = if self.still {
            1.0
        } else {
            emath::easing::cubic_out(((now - since) / 0.24).clamp(0.0, 1.0) as f32)
        };
        let top = safe.top() + if safe.width() >= 760.0 { 26.0 } else { 84.0 };
        let r = Rect::from_min_size(pos2(safe.center().x - size.x / 2.0, top - (1.0 - t) * 90.0), size);
        kit::enamel(&p, r, 27.0);
        self.occupied.push(r);
        if n.error {
            kit::paint(&p, |m| ink::disc(m, pos2(r.left() + 26.0, r.center().y), 5.5, kit::ALERT));
        }
        p.galley(pos2(r.left() + start, r.center().y - words.size().y / 2.0), words, PRINT);
        let x = pos2(r.right() - 28.0, r.center().y);
        if kit::button(ui, x, 42.0, Icon::Close, "Close the message", false, false).clicked() {
            self.engine.send(Command::CloseNotice);
        }
        if to_settings {
            let b = Rect::from_center_size(pos2(x.x - 68.0, x.y), vec2(86.0, 36.0));
            let resp = kit::touch(ui, "notice-settings", b, "Settings", None);
            p.rect_filled(b, CornerRadius::same(18), SHADE);
            Text::new("Settings", 15.0, Weight::Semibold, PRINT).centered(&p, b.center());
            if resp.clicked() {
                self.engine.send(Command::CloseNotice);
                self.open_settings();
            }
        }
    }

    fn keys(&mut self, ctx: &Context, s: &AppState, info: &Info) {
        // The back gesture of a phone.
        let back = ctx.input(|i| i.key_pressed(Key::BrowserBack));
        if ctx.memory(|m| m.focused().is_some()) && !back && !ctx.input(|i| i.key_pressed(Key::Escape)) {
            return; // typing, or a control has the keyboard
        }
        let hit = |k: Key| ctx.input(|i| i.key_pressed(k) && i.modifiers.is_none());
        if hit(Key::Escape) || back {
            if self.settings_open {
                self.settings_open = false;
            } else if s.note.is_some() {
                self.engine.send(Command::CloseNote);
            } else if back {
                #[cfg(target_os = "android")]
                penlight_mobile::leave();
            }
        }
        if self.settings_open || info.key.is_none() {
            return;
        }
        if hit(Key::M) {
            self.engine.send(Command::Mute(!s.muted));
        }
        if hit(Key::D) {
            self.change(info, |s| s.drawing = !s.drawing);
        }
        if hit(Key::Space) {
            self.engine.send(if s.is_on() { Command::Stop } else { Command::Start });
        }
    }
}

impl eframe::App for PenlightApp {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    fn raw_input_hook(&mut self, _ctx: &Context, input: &mut RawInput) {
        let now = input.time.unwrap_or_default();
        if now - self.phone.0 > 0.25 {
            self.phone.0 = now;
            penlight_mobile::look_around();
        }
        // egui does not know what covers the screen on Android, nor the keyboard on iOS.
        let scale = if cfg!(target_os = "android") {
            input.viewport().native_pixels_per_point.unwrap_or(1.0)
        } else {
            1.0
        };
        let [left, top, right, bottom] = penlight_mobile::edges().map(|covered| covered / scale);
        input.safe_area_insets = Some(SafeAreaInsets(epaint::MarginF32 { left, right, top, bottom }));
        let on = self.engine.state().is_on();
        if on != self.phone.1 {
            self.phone.1 = on;
            penlight_mobile::keep_awake(on);
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let (screen, safe) = (ctx.viewport_rect(), ctx.content_rect());
        let (s, info) = (self.engine.state(), self.engine.info());
        // Stays on the first screen until the camera has something to show for the new key.
        let welcome = info.key.is_none() || (self.showing == Showing::Example && s.link == Link::Connecting);

        ui.painter().rect_filled(screen, CornerRadius::ZERO, if welcome { kit::SLATE } else { SHADE });
        let want = match gpu_of(frame) {
            Some(gl) => self.load_picture(gl, welcome),
            None => Showing::Nothing,
        };
        let free = Rect::from_min_max(
            safe.min + vec2(14.0, 16.0),
            pos2(safe.right() - 14.0, safe.bottom() - BARREL - 56.0),
        );
        self.paint_picture(ui, screen, free, want, &s, &info);
        self.occupied.clear();

        if s.lens == Lens::On && !self.devices_listed {
            self.devices_listed = true;
            self.engine.send(Command::ListDevices);
        }
        self.keys(&ctx, &s, &info);
        ui.add_enabled_ui(!self.settings_open, |ui| {
            if welcome {
                self.welcome(ui, safe);
            } else {
                self.live(ui, screen, safe, &s, &info);
            }
        });
        self.notice(ui, safe, &s);
        self.settings(ui, screen, safe, &info);

        let ms = match (s.is_on(), self.showing) {
            (true, _) | (_, Showing::Camera) => 16,
            (_, Showing::Example) if !self.still => 24,
            _ => 120,
        };
        ctx.request_repaint_after(Duration::from_millis(ms));
    }

    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        kit::SLATE.to_normalized_gamma_f32()
    }
}

pub(crate) fn key_place(home: KeyHome) -> &'static str {
    match home {
        KeyHome::Keychain if cfg!(target_os = "android") => "kept encrypted on this phone",
        KeyHome::Keychain => "kept in your system's keychain",
        KeyHome::Browser => "remembered in this browser",
        KeyHome::ThisRun if cfg!(target_arch = "wasm32") => "forgotten when you close this tab",
        KeyHome::ThisRun => "forgotten when you quit, because this system has no keychain",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtitles_follow_the_voice_word_by_word() {
        let t = "Turn the white wheel to the right";
        assert_eq!(spoken_part(t, 0.0), "Turn");
        assert_eq!(spoken_part(t, 0.4), "Turn the white wheel");
        assert_eq!(spoken_part(t, 1.0), t);
        assert_eq!(spoken_part("Größe zählt", 1.0), "Größe zählt");
    }
}
