use crate::app::{key_place, PenlightApp};
use crate::ink::Icon;
use crate::kit::{self, choices, switch_row, word_button, Text, Weight, FAINT, PRINT, SHADE};
use eframe::egui::*;
use penlight_app::{Command, Info};
use penlight_core::{Mirror, Settings, VOICES};

fn heading(ui: &mut Ui, words: &str) {
    ui.add_space(26.0);
    label(ui, words, 17.0, Weight::Semibold, PRINT);
    ui.add_space(8.0);
}

fn label(ui: &mut Ui, words: &str, size: f32, weight: Weight, color: Color32) {
    let g = Text::new(words, size, weight, color).wrap(ui.available_width()).layout(ui.painter());
    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(r.min, g, color);
}

/// A line of text the user can change. True once they are done with it.
fn field(ui: &mut Ui, name: &str, text: &mut String) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(21), SHADE);
    let edit = TextEdit::singleline(text)
        .id(Id::unique(name))
        .font(kit::font(16.0, Weight::Regular))
        .text_color(PRINT)
        .frame(Frame::NONE)
        .margin(Margin::ZERO)
        .align(Align2::LEFT_CENTER)
        .desired_width(r.width() - 36.0);
    ui.put(r.shrink2(vec2(18.0, 6.0)), edit).lost_focus()
}

impl PenlightApp {
    pub(crate) fn open_settings(&mut self) {
        self.settings_open = true;
        self.changing_key = false;
        self.model_names = None;
        self.engine.send(Command::ListDevices);
    }

    pub(crate) fn settings(&mut self, ui: &mut Ui, screen: Rect, safe: Rect, info: &Info) {
        let id = Id::unique("settings");
        let ease = emath::easing::cubic_out;
        let t = ui.ctx().animate_bool_with_time_and_easing(id, self.settings_open, 0.22, ease);
        if t <= 0.0 {
            return;
        }
        ui.painter().rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha((120.0 * t) as u8));
        let wide = safe.width() >= 640.0;
        let panel = if wide {
            let r = Rect::from_min_max(
                pos2(safe.right() - 474.0, safe.top() + 14.0),
                safe.max - vec2(14.0, 14.0),
            );
            r.translate(vec2((1.0 - t) * 500.0, 0.0))
        } else {
            let r =
                Rect::from_min_max(safe.min + vec2(0.0, 12.0), pos2(safe.right(), screen.bottom() + 40.0));
            r.translate(vec2(0.0, (1.0 - t) * r.height()))
        };
        if self.settings_open {
            let outside = ui.interact(screen, id.with("outside"), Sense::click());
            if outside.clicked() && !panel.contains(outside.interact_pointer_pos().unwrap_or(panel.center()))
            {
                self.settings_open = false;
            }
        }
        kit::enamel(ui.painter(), panel, 28.0);

        let pad = if wide { 30.0 } else { 22.0 };
        let head = Rect::from_min_size(panel.min + vec2(pad, 24.0), vec2(panel.width() - 2.0 * pad, 40.0));
        Text::new("Settings", 28.0, Weight::Bold, PRINT).leading(1.2).at(ui.painter(), head.min);
        let close = pos2(head.right() - 14.0, head.center().y - 2.0);
        if kit::button(ui, close, 46.0, Icon::Close, "Close settings", false, false).clicked() {
            self.settings_open = false;
        }

        let bottom = panel.bottom().min(safe.bottom()) - 10.0;
        let body =
            Rect::from_min_max(pos2(head.left(), head.bottom() + 14.0), pos2(panel.right() - 8.0, bottom));
        let mut inner = ui.new_child(UiBuilder::new().id_salt("settings-body").max_rect(body));
        inner.set_clip_rect(body.expand2(vec2(6.0, 0.0)).intersect(screen));
        ScrollArea::vertical().auto_shrink(false).show(&mut inner, |ui| {
            ui.set_max_width(head.width());
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let mut s = info.settings.clone();
            self.rows(ui, &mut s, info);
            if s != info.settings {
                self.engine.send(Command::Change(Box::new(s)));
            }
            ui.add_space(30.0);
        });
    }

    fn rows(&mut self, ui: &mut Ui, s: &mut Settings, info: &Info) {
        ui.add_space(4.0);
        switch_row(
            ui,
            "Draw on the picture",
            "Circles, arrows and labels appear on the thing itself and stay on it when you move.",
            &mut s.drawing,
        );
        ui.add_space(22.0);
        switch_row(
            ui,
            "Second model for hard questions",
            "Maths, small print and tricky problems go to a stronger Gemini model with a sharp photo. Free, on the same key.",
            &mut s.helper,
        );
        ui.add_space(22.0);
        switch_row(ui, "Subtitles", "", &mut s.subtitles);

        heading(ui, "Voice");
        let voices: Vec<(Option<String>, String)> = std::iter::once((None, "Default".to_owned()))
            .chain(VOICES.iter().map(|v| (Some((*v).to_owned()), (*v).to_owned())))
            .collect();
        if let Some(v) = choices(ui, &voices, &s.voice) {
            s.voice = v;
        }

        if info.cameras.len() > 1 {
            heading(ui, "Camera");
            let now = s.camera.clone().or(info.cameras.first().map(|c| c.id.clone())).unwrap_or_default();
            let all: Vec<_> = info.cameras.iter().map(|c| (c.id.clone(), c.name.clone())).collect();
            if let Some(id) = choices(ui, &all, &now) {
                s.camera = Some(id);
            }
        }
        heading(ui, "Mirror the picture");
        let all = [(Mirror::Auto, "Selfie camera only"), (Mirror::On, "Always"), (Mirror::Off, "Never")];
        if let Some(m) = choices(ui, &all.map(|(m, w)| (m, w.to_owned())), &s.mirror) {
            s.mirror = m;
        }
        for (name, found, chosen) in [
            ("Microphone", &info.microphones, &mut s.microphone),
            ("Speaker", &info.speakers, &mut s.speaker),
        ] {
            if found.len() > 1 {
                heading(ui, name);
                let all: Vec<(Option<String>, String)> = std::iter::once((None, "System choice".to_owned()))
                    .chain(found.iter().map(|d| (Some(d.clone()), d.clone())))
                    .collect();
                if let Some(d) = choices(ui, &all, chosen) {
                    *chosen = d;
                }
            }
        }

        heading(ui, "Gemini API key");
        if let Some((tail, home)) = &info.key {
            label(ui, &format!("Ends in {tail}, {}.", key_place(*home)), 14.5, Weight::Regular, FAINT);
        }
        ui.add_space(10.0);
        if self.changing_key {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(23), SHADE);
            let field = Rect::from_min_max(r.min + vec2(20.0, 0.0), r.max - vec2(56.0, 0.0));
            let edit = self.key_field(ui, field);
            if kit::button(ui, pos2(r.right() - 26.0, r.center().y), 42.0, Icon::Paste, "Paste", false, false)
                .clicked()
            {
                edit.request_focus();
                self.paste(ui.ctx());
            }
            ui.add_space(10.0);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if !self.changing_key {
                if word_button(ui, "Use another key", PRINT).clicked() {
                    self.changing_key = true;
                }
                if word_button(ui, "Remove", kit::ALERT).clicked() {
                    self.settings_open = false;
                    self.engine.send(Command::ForgetKey);
                }
            } else {
                if word_button(ui, "Save key", PRINT).clicked() && !self.key.trim().is_empty() {
                    let remember = info.key.as_ref().is_some_and(|k| k.1 != penlight_app::KeyHome::ThisRun);
                    let key = std::mem::take(&mut self.key);
                    self.engine.send(Command::SaveKey { key, remember, start: false });
                    self.changing_key = false;
                }
                if word_button(ui, "Cancel", PRINT).clicked() {
                    self.changing_key = false;
                    self.key.clear();
                }
            }
        });

        heading(ui, "Gemini models");
        label(
            ui,
            "All of them are free of charge on Google's free tier, within its limits.",
            14.5,
            Weight::Regular,
            FAINT,
        );
        ui.add_space(10.0);
        let names = self
            .model_names
            .get_or_insert_with(|| [&s.live_model, &s.locate_model, &s.helper_model].map(Clone::clone));
        let mut done = false;
        let rows = ["Sees and talks", "Finds the exact place to draw", "Hard questions"];
        for (what, name) in rows.iter().zip(names.iter_mut()) {
            label(ui, what, 14.5, Weight::Semibold, PRINT);
            ui.add_space(4.0);
            done |= field(ui, what, name);
            ui.add_space(10.0);
        }
        if done {
            [s.live_model, s.locate_model, s.helper_model] = names.clone();
            *s = std::mem::take(s).tidy();
            self.model_names = None;
        }
    }
}
