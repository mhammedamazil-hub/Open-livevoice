//! The conversation: what the live model says, what it asks the app to do, and the second model.

use crate::engine::{Engine, News};
use penlight_core::marks::parse_box;
use penlight_core::*;
use penlight_gemini::protocol::{self, Reaction};
use penlight_gemini::{
    run, tools, Control, End, GeminiSocket, Inputs, Insight, Retry, ServerEvent, SessionEvent, SetupOptions,
    ToolCall, Wanted,
};
use penlight_rt::{now_ms, spawn};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::mpsc;

/// By the time an answer begins, the picture it is about is at least this old.
const TRAVEL_MS: u64 = 450;
/// Do not ask for exact places again for this long after a refusal, which is mostly a used-up quota.
const REFUSED_MS: u64 = 300_000;

/// A running conversation. Dropping it ends the session.
pub(crate) struct Talk {
    number: u64,
    model: String,
    control: mpsc::Sender<Control>,
    sound: mpsc::Sender<Vec<u8>>,
    was_live: bool,
}

impl Engine {
    pub(crate) fn dial(&mut self, model: String) {
        let Some(key) = self.key.clone() else { return };
        let socket = match GeminiSocket::new(&self.options.endpoints.live, key) {
            Ok(s) => s,
            Err(e) => return self.hang_up(Some(e.say())),
        };
        let setup = SetupOptions {
            model: model.clone(),
            voice: self.settings.voice.clone(),
            instruction: tools::instruction(&self.settings),
            tools: tools::declarations(),
        };
        self.stage.pictures.send_replace(None);
        let (sound, audio) = mpsc::channel(32);
        let (control, orders) = mpsc::channel(32);
        let pictures = self.stage.pictures.subscribe();
        let (tx, mut rx) = mpsc::channel(256);
        self.talks += 1;
        let (number, news) = (self.talks, self.report());
        spawn(async move {
            while let Some(e) = rx.recv().await {
                if news.send(News::Session(number, e)).await.is_err() {
                    break;
                }
            }
        });
        let inputs = Inputs { audio, control: orders, pictures };
        spawn(run(socket, setup, Retry::default(), inputs, tx));
        self.talk = Some(Talk { number, model, control, sound, was_live: false });
    }

    pub(crate) fn send_sound(&mut self, pcm: Vec<u8>) {
        if let Some(t) = self.talk.as_ref().filter(|_| self.state.link == Link::Live) {
            // A full queue means the network is slower than speech: skip rather than pile up.
            let _ = t.sound.try_send(pcm);
        }
    }

    pub(crate) fn pause_sound(&self) {
        self.send(protocol::audio_paused());
    }

    /// Tells the live model that the user flipped the drawing or second-model switch.
    pub(crate) fn announce_switches(&self) {
        self.send(protocol::text(&tools::switched(&self.settings)));
    }

    fn send(&self, message: String) {
        if let Some(t) = self.talk.as_ref().filter(|_| self.state.link == Link::Live) {
            let _ = t.control.try_send(Control::Send(message));
        }
    }

    fn answer(&self, call: &ToolCall, response: Value, reaction: Reaction) {
        self.send(protocol::tool_result(call, response, reaction));
    }

    pub(crate) async fn hear_news(&mut self, n: News) {
        match n {
            News::Session(number, e) => {
                if self.talk.as_ref().is_some_and(|t| t.number == number) {
                    self.on_session(e).await;
                }
            }
            News::Located { key, places } => {
                let mut scene = self.stage.scene.lock().unwrap();
                let now = now_ms();
                for (id, area) in places {
                    match area {
                        Some(area) => scene.settle(key, id, area, now),
                        None => scene.reveal(&[id], now),
                    }
                }
            }
            News::NotLocated(ids, e) => {
                // The live model's own positions stay. Nothing to tell the user.
                tracing::info!("no exact places: {e}");
                if matches!(e, Error::Quota(_) | Error::Model(_) | Error::Auth(_)) {
                    self.no_places_until = now_ms() + REFUSED_MS;
                }
                self.stage.scene.lock().unwrap().reveal(&ids, now_ms());
            }
            News::Thought { call, picture, result } => self.on_thought(&call, picture, result),
        }
    }

    async fn on_session(&mut self, e: SessionEvent) {
        match e {
            SessionEvent::Live => {
                self.apply(Event::Live);
                if let Some(t) = &mut self.talk {
                    t.was_live = true;
                }
                if let Some(c) = &self.camera {
                    c.send_pictures(true);
                }
                self.show();
                self.listen().await;
                let quiet = self.state.notice.is_none() && !self.settings.drawing;
                if std::mem::take(&mut self.new_here) && quiet {
                    self.tell("Tap the pen to let it draw on the picture.");
                }
            }
            SessionEvent::Reconnecting(n) => {
                // What has already arrived is still said.
                self.answer_is_over();
                self.answer_since = None;
                self.apply(Event::Reconnecting(n));
            }
            SessionEvent::Server(e) => self.on_server(e),
            SessionEvent::Ended(End::ByUser) => self.hang_up(None),
            SessionEvent::Ended(End::Quiet) => {
                self.hang_up(None);
                self.tell("Switched off after two quiet minutes.");
            }
            SessionEvent::Ended(End::Failed(e)) => self.on_failure(e),
        }
    }

    /// Some keys have no access to Gemini Live 1. Gemini 4 Live speaks the same protocol, so try
    /// that once before bothering the user.
    fn on_failure(&mut self, e: Error) {
        let never_started = self.talk.take().is_some_and(|t| !t.was_live && t.model != FALLBACK_LIVE_MODEL);
        if never_started && !self.fell_back && matches!(e, Error::Model(_) | Error::Quota(_)) {
            tracing::warn!("{e}; trying {FALLBACK_LIVE_MODEL}");
            self.fell_back = true;
            self.dial(FALLBACK_LIVE_MODEL.into());
            self.tell("Gemini Live 1 isn't available for this key right now. Using Gemini 4 Live.");
        } else {
            self.hang_up(Some(e.say()));
        }
    }

    fn on_server(&mut self, e: ServerEvent) {
        match &e {
            ServerEvent::Audio { .. } | ServerEvent::Said(_) | ServerEvent::Tools(_) => {
                self.answer_since.get_or_insert(now_ms());
            }
            ServerEvent::Interrupted | ServerEvent::TurnDone => self.answer_since = None,
            _ => {}
        }
        match e {
            ServerEvent::Audio { pcm, rate } => {
                if self.state.phase != Phase::Speaking {
                    self.ear.answer_begins();
                }
                self.unfinished = true;
                self.answer_ms += pcm.len() as f32 / 2.0 / rate as f32 * 1000.0;
                if let Some(a) = &self.audio {
                    a.speaker().push(&pcm, rate);
                }
                self.apply(Event::Voice);
            }
            ServerEvent::Interrupted => {
                self.silence();
                self.apply(Event::Interrupted);
                if self.ear.someone_talks() {
                    self.apply(Event::SpeechStart);
                }
            }
            ServerEvent::AllSaid => self.unfinished = false,
            ServerEvent::TurnDone => {
                self.unfinished = false;
                self.apply(Event::TurnDone);
            }
            ServerEvent::Heard(t) => self.apply(Event::Heard(t)),
            ServerEvent::Said(t) => self.apply(Event::Said(t)),
            ServerEvent::Tools(calls) => calls.into_iter().for_each(|c| self.do_tool(c)),
            ServerEvent::Ready | ServerEvent::Leaving | ServerEvent::Handle(_) => {}
        }
    }

    fn do_tool(&mut self, call: ToolCall) {
        match call.name.as_str() {
            tools::DRAW => self.draw(&call),
            tools::CLEAR => {
                self.stage.scene.lock().unwrap().clear();
                self.answer(&call, json!({ "result": "cleared" }), Reaction::Silent);
            }
            tools::THINK => self.think(call),
            other => {
                let error = json!({ "error": format!("There is no tool called {other}.") });
                self.answer(&call, error, Reaction::WhenIdle);
            }
        }
    }

    fn draw(&mut self, call: &ToolCall) {
        let refuse = |why: &str| (json!({ "error": why }), Reaction::WhenIdle);
        let (response, reaction) = if !self.settings.drawing {
            refuse("The user has drawing switched off. Explain in words.")
        } else {
            let now = now_ms();
            // The model saw the picture before it began to answer, not the one on screen now.
            let began = self.answer_since.unwrap_or(now);
            let seen = self.album.iter().rev().find(|p| p.at_ms + TRAVEL_MS <= began);
            // The very first picture can reach Gemini a moment before it reaches the album.
            let first = || self.stage.pictures.borrow().clone();
            match seen.or(self.album.front()).cloned().or_else(first) {
                None => refuse("The camera is off, so there is nothing to draw on."),
                Some(picture) => {
                    let marks = parse_marks(&call.args, picture.aspect);
                    if marks.is_empty() {
                        refuse("No usable positions. Give box_2d as [ymin, xmin, ymax, xmax] from 0 to 1000.")
                    } else {
                        let keep = call.args.get("keep").and_then(Value::as_bool) == Some(true);
                        self.place(&picture, marks, keep, now);
                        (json!({ "result": "on screen" }), Reaction::Silent)
                    }
                }
            }
        };
        self.answer(call, response, reaction);
    }

    /// The live model sees small pictures and points roughly. So a quick look at a sharp photo by
    /// another model finds the exact place first, and only then the marks appear.
    fn place(&mut self, picture: &Arc<Picture>, marks: Vec<Mark>, keep: bool, now: u64) {
        let things: Vec<_> = marks
            .iter()
            .map(|m| m.target.clone().filter(|_| !matches!(m.kind, MarkKind::Line | MarkKind::Path)))
            .collect();
        let mut wanted: Vec<Wanted> = vec![];
        let locator = self.locator();
        {
            let mut scene = self.stage.scene.lock().unwrap();
            let ids = scene.place(Some(picture.key), marks, keep, now);
            if locator.is_some() {
                let named = ids.into_iter().zip(things).filter_map(|(id, t)| Some((id, t?)));
                wanted.extend(named.map(|(id, thing)| Wanted { id, thing, near: None }));
                scene.hold(&wanted.iter().map(|w| w.id).collect::<Vec<_>>(), now);
            }
        }
        let Some(locator) = locator.filter(|_| !wanted.is_empty()) else { return };
        let photo = self.camera.as_ref().map(|c| c.photo());
        let (scene, news, picture) = (self.stage.scene.clone(), self.report(), picture.clone());
        spawn(async move {
            let photo = match photo {
                Some(p) => p.await.ok().map(Arc::new),
                None => None,
            };
            let picture = photo.unwrap_or(picture);
            {
                let scene = scene.lock().unwrap();
                let per_mille = |v: f32| (v.clamp(0.0, 1.0) * 1000.0) as u32;
                for w in &mut wanted {
                    let at = scene.seen_in(w.id, picture.key);
                    w.near = at.map(|p| [per_mille(p.y), per_mille(p.x / picture.aspect)]);
                }
            }
            let ids = wanted.iter().map(|w| w.id);
            let n = match locator.locate(&picture.jpeg, &wanted).await {
                Ok(found) => {
                    let place = |id| {
                        let (_, b) = found.iter().find(|f| f.0 == id)?;
                        parse_box(b, picture.aspect)
                    };
                    News::Located { key: picture.key, places: ids.map(|id| (id, place(id))).collect() }
                }
                Err(e) => News::NotLocated(ids.collect(), e),
            };
            let _ = news.send(n).await;
        });
    }

    fn think(&mut self, call: ToolCall) {
        let question = call.args.get("question").and_then(Value::as_str).unwrap_or("").to_owned();
        let Some(helper) = self.helper() else {
            let off =
                json!({ "error": "The second model is switched off. Answer as well as you can yourself." });
            return self.answer(&call, off, Reaction::WhenIdle);
        };
        self.pondering += 1;
        self.apply(Event::Deep(true));
        let photo = self.camera.as_ref().map(|c| c.photo());
        let (draw, news) = (self.settings.drawing, self.report());
        spawn(async move {
            let photo = match photo {
                Some(p) => p.await.ok(),
                None => None,
            };
            let jpeg = photo.as_ref().map(|p| p.jpeg.as_slice());
            let result = helper.think(jpeg, &question, draw).await;
            let picture = photo.as_ref().map(|p| (p.key, p.aspect));
            let _ = news.send(News::Thought { call, picture, result }).await;
        });
    }

    fn on_thought(&mut self, call: &ToolCall, picture: Option<(u64, f32)>, result: Result<Insight>) {
        self.pondering = self.pondering.saturating_sub(1);
        self.apply(Event::Deep(self.pondering > 0));
        if self.talk.is_none() {
            return;
        }
        let response = match result {
            Ok(i) => {
                let mut drawn = 0;
                if let Some((key, aspect)) = picture.filter(|_| self.settings.drawing) {
                    let marks = parse_marks(&json!({ "marks": i.marks }), aspect);
                    drawn = marks.len();
                    if drawn > 0 {
                        let mut scene = self.stage.scene.lock().unwrap();
                        scene.place(Some(key), marks, false, now_ms());
                    }
                }
                let shown = !i.written.is_empty();
                if shown {
                    let title = if i.title.is_empty() { "Worked out".into() } else { i.title };
                    self.apply(Event::Note(Some(Note { title, body: i.written })));
                }
                json!({ "answer": i.answer, "marks_drawn": drawn, "shown_in_writing": shown })
            }
            Err(e) => {
                tracing::warn!("{e}");
                let why = match e {
                    Error::Quota(_) => "The second model has reached its free limit for now.",
                    Error::Model(_) => "The second model is not available for this key.",
                    _ => "The second model did not answer.",
                };
                json!({ "error": format!("{why} Answer yourself and say that you could not double-check.") })
            }
        };
        self.answer(call, response, Reaction::WhenIdle);
    }
}
