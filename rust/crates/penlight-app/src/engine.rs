use crate::talk::Talk;
use crate::{Command, Info, Options};
use penlight_audio::{dsp::meter, Audio, Ear, Lost, MicChunk, Voice};
use penlight_camera::{list_cameras, Camera, CameraConfig, Stage, Viewfinder};
use penlight_core::*;
use penlight_gemini::{Helper, Insight, SessionEvent, ToolCall};
use penlight_rt::{now_ms, sleep, spawn};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, watch};

/// Pictures the live model may still be talking about.
const ALBUM: usize = 12;
/// Quiet for this long after the last word, and an answer is over.
const PAUSE_MS: u64 = 400;
/// As long as Gemini has not finished an answer, a silence is only the network being slow.
const GAP_MS: u64 = 2500;

/// A mark waits this long for its exact place before it appears where the live model put it.
const HOLD_MS: u64 = 2000;

/// Results that come back from background work.
pub(crate) enum News {
    /// From conversation number `.0`. Late news from an earlier one is ignored.
    Session(u64, SessionEvent),
    /// Where the marks belong in picture `key`. `None` for those that were not found.
    Located {
        key: u64,
        places: Vec<(u32, Option<Area>)>,
    },
    /// No exact places for these marks.
    NotLocated(Vec<u32>, Error),
    Thought {
        call: ToolCall,
        picture: Option<(u64, f32)>,
        result: Result<Insight>,
    },
}

pub(crate) struct Engine {
    pub(crate) options: Options,
    pub(crate) settings: Settings,
    pub(crate) key: Option<ApiKey>,
    info: Arc<Mutex<Info>>,
    pub(crate) state: AppState,
    publish: watch::Sender<AppState>,
    wake: Arc<dyn Fn() + Send + Sync>,

    pub(crate) stage: Stage,
    view: Viewfinder,
    pub(crate) camera: Option<Camera>,
    wants_camera: bool,
    camera_lost: (mpsc::Sender<Error>, Option<mpsc::Receiver<Error>>),
    pub(crate) album: VecDeque<Arc<Picture>>,

    pub(crate) audio: Option<Audio>,
    audio_lost: (mpsc::Sender<Lost>, Option<mpsc::Receiver<Lost>>),
    mic: (mpsc::Sender<MicChunk>, Option<mpsc::Receiver<MicChunk>>),
    listening: bool,
    pub(crate) ear: Ear,
    /// When a sound device last went away.
    losses: Vec<u64>,
    /// Gemini has more to say in this answer.
    pub(crate) unfinished: bool,
    /// When the first piece of this answer came. Gemini has seen no picture after that.
    pub(crate) answer_since: Option<u64>,
    pub(crate) quiet_since: Option<u64>,
    /// Length of the answer being spoken, to keep subtitles in step with the voice.
    pub(crate) answer_ms: f32,

    pub(crate) talk: Option<Talk>,
    pub(crate) talks: u64,
    pub(crate) fell_back: bool,
    pub(crate) pondering: u32,
    /// Looking up exact places was refused: not again before this time.
    pub(crate) no_places_until: u64,
    /// The key was entered just now: point out the pen once.
    pub(crate) new_here: bool,
    news: (mpsc::Sender<News>, Option<mpsc::Receiver<News>>),
    /// Tick quickly only while there is something to animate.
    busy: Arc<AtomicBool>,
}

fn pair<T>(n: usize) -> (mpsc::Sender<T>, Option<mpsc::Receiver<T>>) {
    let (tx, rx) = mpsc::channel(n);
    (tx, Some(rx))
}

impl Engine {
    pub(crate) fn new(
        options: Options,
        settings: Settings,
        key: Option<ApiKey>,
        info: Arc<Mutex<Info>>,
        view: Viewfinder,
        publish: watch::Sender<AppState>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let stage = Stage::default();
        stage.tracking.store(settings.drawing, Ordering::Relaxed);
        Self {
            ear: Ear::new(settings.voice_threshold_db),
            options,
            settings,
            key,
            info,
            state: AppState::default(),
            publish,
            wake,
            stage,
            view,
            camera: None,
            wants_camera: true,
            camera_lost: pair(4),
            album: VecDeque::new(),
            audio: None,
            audio_lost: pair(8),
            mic: pair(64),
            listening: false,
            losses: vec![],
            unfinished: false,
            answer_since: None,
            quiet_since: None,
            answer_ms: 0.0,
            talk: None,
            talks: 0,
            fell_back: false,
            pondering: 0,
            no_places_until: 0,
            new_here: false,
            news: pair(256),
            busy: Arc::default(),
        }
    }

    pub(crate) async fn run(mut self, mut orders: mpsc::Receiver<Command>) {
        let mut news = self.news.1.take().expect("runs once");
        let mut mic = self.mic.1.take().expect("runs once");
        let mut audio_lost = self.audio_lost.1.take().expect("runs once");
        let mut camera_lost = self.camera_lost.1.take().expect("runs once");
        let mut pictures = self.stage.pictures.subscribe();
        let (beat, mut beats) = mpsc::channel(1);
        let busy = self.busy.clone();
        spawn(async move {
            loop {
                let ms = if busy.load(Ordering::Relaxed) { 40 } else { 250 };
                sleep(Duration::from_millis(ms)).await;
                if beat.send(()).await.is_err() {
                    break;
                }
            }
        });

        if self.options.preview && self.key.is_some() {
            self.open_camera().await;
            self.show();
        }
        loop {
            tokio::select! {
                order = orders.recv() => match order {
                    Some(c) => self.obey(c).await,
                    None => break,
                },
                Some(n) = news.recv() => self.hear_news(n).await,
                Some(chunk) = mic.recv() => self.hear(chunk),
                Some(Lost(device)) = audio_lost.recv() => self.lost_sound(device).await,
                Some(e) = camera_lost.recv() => {
                    self.close_camera();
                    self.complain(&e);
                }
                Ok(()) = pictures.changed() => {
                    if let Some(p) = pictures.borrow_and_update().clone() {
                        self.album.push_back(p);
                        self.album.truncate_front(ALBUM);
                    }
                }
                Some(()) = beats.recv() => self.tick(),
            }
            self.show();
        }
        self.hang_up(None);
    }

    // ── small helpers ──────────────────────────────────────────────────────────────────────

    pub(crate) fn apply(&mut self, e: Event) {
        self.state.apply(e, now_ms());
    }

    pub(crate) fn tell(&mut self, text: impl Into<String>) {
        let n = Notice { text: text.into(), error: false };
        self.apply(Event::Notice(Some(n)));
    }

    pub(crate) fn complain(&mut self, e: &Error) {
        tracing::warn!("{e}");
        self.apply(Event::Notice(Some(Notice { text: e.say(), error: true })));
    }

    pub(crate) fn show(&mut self) {
        let marks = self.stage.scene.lock().unwrap().marks();
        if marks != self.state.marks {
            self.apply(Event::Marks(marks));
        }
        self.busy.store(self.state.is_on(), Ordering::Relaxed);
        if *self.publish.borrow() != self.state {
            self.publish.send_replace(self.state.clone());
            (self.wake)();
        }
    }

    pub(crate) fn report(&self) -> mpsc::Sender<News> {
        self.news.0.clone()
    }

    fn update_info(&self, change: impl FnOnce(&mut Info)) {
        change(&mut self.info.lock().unwrap());
        (self.wake)();
    }

    /// The model for hard questions, if the user wants it.
    pub(crate) fn helper(&self) -> Option<Helper> {
        self.settings.helper.then(|| self.second(&self.settings.helper_model))?
    }

    /// The model that finds the exact place of a mark.
    pub(crate) fn locator(&self) -> Option<Helper> {
        (now_ms() >= self.no_places_until).then(|| self.second(&self.settings.locate_model))?
    }

    fn second(&self, model: &str) -> Option<Helper> {
        let endpoints = self.options.endpoints.clone();
        Some(Helper { key: self.key.clone()?, model: model.to_owned(), endpoints })
    }

    // ── orders from the screen ─────────────────────────────────────────────────────────────

    async fn obey(&mut self, c: Command) {
        match c {
            Command::Start => {
                self.fell_back = false;
                self.start().await;
            }
            Command::Stop => self.hang_up(None),
            Command::Mute(on) => self.mute(on).await,
            Command::Camera(true) => {
                self.wants_camera = true;
                self.open_camera().await;
            }
            Command::Camera(false) => {
                self.wants_camera = false;
                self.close_camera();
            }
            Command::FlipCamera => self.flip().await,
            Command::SaveKey { key, remember, start } => {
                let Some(key) = ApiKey::new(key) else {
                    return self.complain(&Error::MissingKey);
                };
                let home = self.options.vault.save_key(&key, remember);
                self.update_info(|i| i.key = Some((key.tail(), home)));
                self.key = Some(key);
                if start {
                    self.new_here = true;
                    self.fell_back = false;
                    self.start().await;
                }
            }
            Command::ForgetKey => {
                self.hang_up(None);
                self.close_camera();
                self.options.vault.forget_key();
                self.key = None;
                self.update_info(|i| i.key = None);
            }
            Command::Change(s) => self.change(s.tidy()).await,
            Command::ClearMarks => self.stage.scene.lock().unwrap().clear(),
            Command::CloseNote => self.apply(Event::Note(None)),
            Command::CloseNotice => self.apply(Event::Notice(None)),
            Command::ListDevices => self.list_devices().await,
        }
    }

    async fn change(&mut self, new: Settings) {
        let old = std::mem::replace(&mut self.settings, new.clone());
        if let Err(e) = self.options.vault.save_settings(&new) {
            self.complain(&e);
        }
        self.ear.set_threshold(new.voice_threshold_db);
        self.update_info(|i| i.settings = new.clone());
        if new.drawing != old.drawing {
            self.stage.tracking.store(new.drawing, Ordering::Relaxed);
            self.stage.scene.lock().unwrap().reset();
        }
        if (new.drawing, new.helper) != (old.drawing, old.helper) {
            self.announce_switches();
        }
        if new.camera != old.camera && self.camera.is_some() {
            self.close_camera();
            self.open_camera().await;
        }
        self.update_mirror();
        if self.state.is_on() {
            if new.microphone != old.microphone && self.listening {
                self.listen().await;
            }
            if new.speaker != old.speaker {
                self.open_speaker().await;
            }
            if (&new.live_model, &new.voice) != (&old.live_model, &old.voice) {
                self.tell("The new voice or model starts the next time you switch on.");
            }
        }
    }

    async fn list_devices(&mut self) {
        let cameras = list_cameras().await;
        let (microphones, speakers) = match self.sound() {
            Some(a) => a.devices().await,
            None => Default::default(),
        };
        self.update_info(|i| {
            i.cameras = cameras;
            i.microphones = microphones;
            i.speakers = speakers;
        });
    }

    async fn start(&mut self) {
        if self.talk.is_some() {
            return;
        }
        if self.key.is_none() {
            return self.complain(&Error::MissingKey);
        }
        self.apply(Event::Connecting);
        self.show();
        #[cfg(target_arch = "wasm32")]
        if self.wants_camera && self.camera.is_none() {
            // One question for camera and microphone instead of two.
            let wish = penlight_camera::wish(self.settings.camera.as_deref());
            penlight_rt::media::ask_for_both(wish).await;
        }
        if self.wants_camera {
            self.open_camera().await;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !self.state.muted {
            penlight_audio::ask_for_microphone().await;
        }
        self.open_speaker().await;
        self.dial(self.settings.live_model.clone());
    }

    /// Ends the conversation. The camera picture stays, but nothing is sent any more.
    pub(crate) fn hang_up(&mut self, problem: Option<String>) {
        self.talk = None;
        self.listening = false;
        self.answer_is_over();
        self.answer_since = None;
        self.pondering = 0;
        self.album.clear();
        if let Some(a) = &self.audio {
            a.stop_listening();
            a.close_speaker();
        }
        if let Some(c) = &self.camera {
            c.send_pictures(false);
        }
        self.stage.scene.lock().unwrap().clear();
        self.apply(Event::Ended(problem));
    }

    // ── camera ─────────────────────────────────────────────────────────────────────────────

    async fn open_camera(&mut self) {
        if self.camera.is_some() {
            return;
        }
        self.apply(Event::Lens(Lens::Starting));
        self.show();
        let config = CameraConfig {
            id: self.settings.camera.clone(),
            upload_edge: self.settings.upload_edge,
            upload_quality: self.settings.upload_quality,
        };
        let opened = Camera::open(
            config,
            self.stage.clone(),
            self.view.clone(),
            #[cfg(not(target_arch = "wasm32"))]
            self.options.cameras.clone(),
            self.camera_lost.0.clone(),
        )
        .await;
        match opened {
            Ok(c) => {
                c.send_pictures(self.state.link == Link::Live);
                self.camera = Some(c);
                self.apply(Event::Lens(Lens::On));
            }
            Err(e) => {
                self.apply(Event::Lens(Lens::Off));
                self.complain(&e);
            }
        }
        self.update_mirror();
    }

    fn close_camera(&mut self) {
        self.camera = None;
        self.stage.pictures.send_replace(None);
        self.stage.scene.lock().unwrap().reset();
        self.album.clear();
        self.apply(Event::Lens(Lens::Off));
    }

    fn update_mirror(&self) {
        let selfie = self.camera.as_ref().is_some_and(Camera::is_selfie);
        let mirrored = match self.settings.mirror {
            Mirror::Auto => selfie,
            Mirror::On => true,
            Mirror::Off => false,
        };
        self.update_info(|i| i.mirrored = mirrored);
    }

    async fn flip(&mut self) {
        #[cfg(target_arch = "wasm32")]
        let side = self.camera.as_ref().and_then(Camera::other_side);
        #[cfg(not(target_arch = "wasm32"))]
        let side: Option<Option<String>> = None;
        let next = match side {
            Some(id) => id,
            None => {
                let all = list_cameras().await;
                if all.len() < 2 {
                    return self.tell("This is the only camera here.");
                }
                let now = self.settings.camera.as_ref();
                let at = all.iter().position(|c| Some(&c.id) == now).unwrap_or(0);
                Some(all[(at + 1) % all.len()].id.clone())
            }
        };
        let mut s = self.settings.clone();
        s.camera = next;
        self.change(s).await;
    }

    // ── sound ──────────────────────────────────────────────────────────────────────────────

    fn sound(&mut self) -> Option<&Audio> {
        if self.audio.is_none() {
            match Audio::start(self.audio_lost.0.clone()) {
                Ok(a) => self.audio = Some(a),
                Err(e) => self.complain(&e),
            }
        }
        self.audio.as_ref()
    }

    /// Without a speaker the conversation still works, with subtitles.
    async fn open_speaker(&mut self) {
        let device = self.settings.speaker.clone();
        self.ear.start_over();
        let Some(a) = self.sound() else { return };
        if a.open_speaker(device).await.is_err() {
            self.tell("No speaker found. You can still read the answers as subtitles.");
        }
    }

    pub(crate) async fn listen(&mut self) {
        if self.state.muted {
            return;
        }
        let (device, sink) = (self.settings.microphone.clone(), self.mic.0.clone());
        let Some(a) = self.sound() else { return };
        match a.listen(device, sink).await {
            Ok(()) => {
                self.listening = true;
                self.ear.start_over();
            }
            Err(e) => {
                self.listening = false;
                self.apply(Event::Muted(true));
                self.complain(&e);
            }
        }
    }

    async fn mute(&mut self, on: bool) {
        self.apply(Event::Muted(on));
        if on {
            self.listening = false;
            if let Some(a) = &self.audio {
                a.stop_listening();
            }
            self.pause_sound();
        } else if self.state.link == Link::Live {
            #[cfg(not(target_arch = "wasm32"))]
            penlight_audio::ask_for_microphone().await;
            self.listen().await;
        }
    }

    /// Plugging headphones in or out takes a device away for a moment. Carry on with whatever is
    /// the default now, but not for ever.
    async fn lost_sound(&mut self, d: Device) {
        let now = now_ms();
        self.losses.retain(|t| now - t < 10_000);
        self.losses.push(now);
        let again = self.losses.len() <= 5;
        match d {
            Device::Microphone if self.listening && again => self.listen().await,
            Device::Microphone if self.listening => {
                self.listening = false;
                self.apply(Event::Muted(true));
                self.complain(&Error::Lost(d));
            }
            Device::Speaker if self.state.is_on() && again => self.open_speaker().await,
            Device::Speaker if self.state.is_on() => self.complain(&Error::Lost(d)),
            _ => {}
        }
    }

    /// How loud the app's own voice is, while there is any.
    fn own_voice(&self) -> Option<f32> {
        let s = self.audio.as_ref()?.speaker();
        (self.state.phase == Phase::Speaking || s.left_ms() > 0).then(|| s.level())
    }

    fn hear(&mut self, chunk: MicChunk) {
        if !self.listening {
            return;
        }
        let now = meter(chunk.level);
        let k = if now > self.state.heard { 0.6 } else { 0.25 };
        self.apply(Event::MicLevel(self.state.heard + (now - self.state.heard) * k));

        let own = self.own_voice();
        let heard = self.ear.hear(chunk, own);
        match heard.voice {
            // Over its own voice, Gemini decides whether that was an interruption, and says so.
            Some(Voice::Started) if own.is_none() => self.apply(Event::SpeechStart),
            Some(Voice::Stopped) => self.apply(Event::SpeechEnd),
            _ => {}
        }
        heard.send.into_iter().for_each(|pcm| self.send_sound(pcm));
    }

    /// Stop talking, now.
    pub(crate) fn silence(&mut self) {
        self.answer_is_over();
        if let Some(a) = &self.audio {
            a.speaker().flush();
        }
    }

    pub(crate) fn answer_is_over(&mut self) {
        self.answer_ms = 0.0;
        self.unfinished = false;
        self.quiet_since = None;
    }

    fn tick(&mut self) {
        let playing = self.audio.as_ref().map(|a| (a.speaker().level(), a.speaker().left_ms()));
        let (level, left) = playing.unwrap_or_default();
        if (level - self.state.said).abs() > 0.015 {
            self.apply(Event::VoiceLevel(level));
        }
        if self.state.phase == Phase::Speaking {
            if left > 0 {
                self.quiet_since = None;
                let heard = 1.0 - left as f32 / self.answer_ms.max(left as f32);
                self.apply(Event::Spoken(heard));
            } else {
                let now = now_ms();
                let patience = if self.unfinished { GAP_MS } else { PAUSE_MS };
                if now - *self.quiet_since.get_or_insert(now) > patience {
                    self.answer_is_over();
                    if let Some(a) = &self.audio {
                        a.speaker().rest();
                    }
                    self.apply(Event::Quiet);
                }
            }
        }
        if !self.listening && self.state.heard > 0.0 {
            self.apply(Event::MicLevel(0.0));
        }
        self.stage.scene.lock().unwrap().reveal_late(now_ms(), HOLD_MS);
        self.apply(Event::Tick);
    }
}

trait TruncateFront {
    fn truncate_front(&mut self, n: usize);
}
impl<T> TruncateFront for VecDeque<T> {
    fn truncate_front(&mut self, n: usize) {
        while self.len() > n {
            self.pop_front();
        }
    }
}
