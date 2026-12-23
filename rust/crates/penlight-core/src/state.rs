//! The conversation as the screen sees it. [`AppState::apply`] is a pure function of state, event
//! and time, so every transition can be tested without a microphone or a network.

/// Give up waiting for an answer and go back to listening.
const THINKING_LIMIT_MS: u64 = 12_000;
/// How long a finished subtitle stays up.
const CAPTION_LINGER_MS: u64 = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Link {
    #[default]
    Off,
    Connecting,
    Live,
    Reconnecting(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Idle,
    Listening,
    /// The user is talking.
    Hearing,
    Thinking,
    Speaking,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lens {
    #[default]
    Off,
    Starting,
    On,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    User,
    Penlight,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Caption {
    pub who: Who,
    pub text: String,
    /// The turn is over: the next words start a new caption.
    pub closed: bool,
    pub since_ms: u64,
}

/// A written answer from the second model, for things that are hard to follow by ear.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    pub error: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct AppState {
    pub link: Link,
    pub phase: Phase,
    pub phase_since_ms: u64,
    pub muted: bool,
    pub lens: Lens,
    /// Microphone level, 0..=1.
    pub heard: f32,
    /// Level of the voice being played, 0..=1.
    pub said: f32,
    pub caption: Option<Caption>,
    /// How much of the caption has been spoken so far, 0..=1.
    pub spoken: f32,
    /// The second model is working.
    pub deep: bool,
    pub marks: usize,
    pub note: Option<Note>,
    pub notice: Option<Notice>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Connecting,
    Live,
    Reconnecting(u32),
    /// The conversation ended, with a message when something went wrong.
    Ended(Option<String>),
    Muted(bool),
    Lens(Lens),
    SpeechStart,
    SpeechEnd,
    /// Audio from the model arrived.
    Voice,
    TurnDone,
    /// Everything received has been played.
    Quiet,
    Interrupted,
    Heard(String),
    Said(String),
    Spoken(f32),
    MicLevel(f32),
    VoiceLevel(f32),
    Deep(bool),
    Marks(usize),
    Note(Option<Note>),
    Notice(Option<Notice>),
    Tick,
}

impl AppState {
    /// Switched on, whether or not the connection is up yet.
    pub fn is_on(&self) -> bool {
        self.link != Link::Off
    }

    fn go(&mut self, phase: Phase, now: u64) {
        if self.phase != phase {
            self.phase = phase;
            self.phase_since_ms = now;
        }
    }

    fn rest(&mut self, now: u64) {
        let calm = if self.link == Link::Live && !self.muted { Phase::Listening } else { Phase::Idle };
        self.go(calm, now);
    }

    fn say(&mut self, who: Who, text: &str, now: u64) {
        match &mut self.caption {
            Some(c) if c.who == who && !c.closed => {
                c.text.push_str(text);
                c.since_ms = now;
            }
            _ => {
                let text = text.trim_start();
                if !text.is_empty() {
                    self.spoken = if who == Who::User { 1.0 } else { 0.0 };
                    self.caption = Some(Caption { who, text: text.to_owned(), closed: false, since_ms: now });
                }
            }
        }
    }

    fn close_caption(&mut self, now: u64) {
        if let Some(c) = &mut self.caption {
            c.closed = true;
            c.since_ms = now;
        }
    }

    pub fn apply(&mut self, event: Event, now: u64) {
        match event {
            Event::Connecting => {
                self.link = Link::Connecting;
                self.notice = None;
                self.caption = None;
                self.go(Phase::Idle, now);
            }
            Event::Live => {
                self.link = Link::Live;
                self.rest(now);
            }
            Event::Reconnecting(n) => {
                self.link = Link::Reconnecting(n);
                self.said = 0.0;
                self.close_caption(now);
                self.go(Phase::Idle, now);
            }
            Event::Ended(problem) => {
                self.link = Link::Off;
                self.heard = 0.0;
                self.said = 0.0;
                self.deep = false;
                self.caption = None;
                self.go(Phase::Idle, now);
                if let Some(text) = problem {
                    self.notice = Some(Notice { text, error: true });
                }
            }
            Event::Muted(m) => {
                self.muted = m;
                if m {
                    self.heard = 0.0;
                }
                if matches!(self.phase, Phase::Idle | Phase::Listening | Phase::Hearing) {
                    self.rest(now);
                }
            }
            Event::Lens(l) => self.lens = l,
            Event::SpeechStart => {
                if self.link == Link::Live && !self.muted {
                    self.go(Phase::Hearing, now);
                }
            }
            Event::SpeechEnd => {
                if self.phase == Phase::Hearing {
                    self.go(Phase::Thinking, now);
                }
            }
            Event::Voice => {
                if self.link == Link::Live {
                    self.go(Phase::Speaking, now);
                }
            }
            Event::TurnDone => {
                self.close_caption(now);
                if self.phase == Phase::Thinking {
                    self.rest(now);
                }
            }
            Event::Quiet => {
                self.spoken = 1.0;
                if let Some(c) = &mut self.caption {
                    c.since_ms = now;
                }
                if self.phase == Phase::Speaking {
                    self.rest(now);
                }
            }
            Event::Interrupted => {
                self.said = 0.0;
                self.close_caption(now);
                if self.phase == Phase::Speaking {
                    self.rest(now);
                }
            }
            Event::Heard(t) => {
                // The user's words are often written down after the answer to them has begun. They
                // must not wipe its first half off the screen.
                let answering = self.caption.as_ref().is_some_and(|c| c.who == Who::Penlight && !c.closed);
                if !answering {
                    self.say(Who::User, &t, now);
                }
            }
            Event::Said(t) => self.say(Who::Penlight, &t, now),
            Event::Spoken(k) => self.spoken = k.clamp(0.0, 1.0),
            Event::MicLevel(l) => self.heard = l.clamp(0.0, 1.0),
            Event::VoiceLevel(l) => self.said = l.clamp(0.0, 1.0),
            Event::Deep(on) => self.deep = on,
            Event::Marks(n) => self.marks = n,
            Event::Note(n) => self.note = n,
            Event::Notice(n) => self.notice = n,
            Event::Tick => {
                if self.phase == Phase::Thinking
                    && !self.deep
                    && now.saturating_sub(self.phase_since_ms) > THINKING_LIMIT_MS
                {
                    self.rest(now);
                }
                let done = self.caption.as_ref().is_some_and(|c| {
                    let still_talking = c.who == Who::Penlight && self.phase == Phase::Speaking;
                    !still_talking && now.saturating_sub(c.since_ms) > CAPTION_LINGER_MS
                });
                if done {
                    self.caption = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live() -> AppState {
        let mut s = AppState::default();
        s.apply(Event::Connecting, 0);
        s.apply(Event::Live, 1);
        s
    }

    #[test]
    fn a_whole_turn() {
        let mut s = live();
        assert_eq!(s.phase, Phase::Listening);
        s.apply(Event::SpeechStart, 100);
        assert_eq!(s.phase, Phase::Hearing);
        s.apply(Event::SpeechEnd, 900);
        assert_eq!(s.phase, Phase::Thinking);
        s.apply(Event::Voice, 1200);
        s.apply(Event::TurnDone, 2000);
        assert_eq!(s.phase, Phase::Speaking, "keeps speaking until the audio has been heard");
        s.apply(Event::Quiet, 2600);
        assert_eq!(s.phase, Phase::Listening);
    }

    #[test]
    fn whoever_is_heard_is_shown() {
        let mut s = live();
        s.apply(Event::SpeechStart, 10);
        // The answer began before the user's last noise had ended.
        s.apply(Event::Voice, 20);
        assert_eq!(s.phase, Phase::Speaking);
        s.apply(Event::Interrupted, 30);
        assert_eq!(s.phase, Phase::Listening);
        s.apply(Event::SpeechStart, 31);
        assert_eq!(s.phase, Phase::Hearing);
    }

    #[test]
    fn waiting_ends_unless_the_second_model_is_busy() {
        let mut s = live();
        s.apply(Event::SpeechStart, 0);
        s.apply(Event::SpeechEnd, 100);
        s.apply(Event::Deep(true), 200);
        s.apply(Event::Tick, 20_000);
        assert_eq!(s.phase, Phase::Thinking);
        s.apply(Event::Deep(false), 20_100);
        s.apply(Event::Tick, 20_200);
        assert_eq!(s.phase, Phase::Listening);
    }

    #[test]
    fn muting_rests_and_ignores_speech() {
        let mut s = live();
        s.apply(Event::Muted(true), 5);
        assert_eq!(s.phase, Phase::Idle);
        s.apply(Event::SpeechStart, 6);
        assert_eq!(s.phase, Phase::Idle);
        s.apply(Event::Muted(false), 7);
        assert_eq!(s.phase, Phase::Listening);
    }

    #[test]
    fn captions_join_within_a_turn_and_restart_after_it() {
        let mut s = live();
        s.apply(Event::Heard(" how do I".into()), 0);
        s.apply(Event::Heard(" close this?".into()), 1);
        assert_eq!(s.caption.as_ref().unwrap().text, "how do I close this?");
        s.apply(Event::Said("Turn the".into()), 2);
        s.apply(Event::Said(" wheel.".into()), 3);
        assert_eq!(s.caption.as_ref().unwrap().text, "Turn the wheel.");
        s.apply(Event::TurnDone, 4);
        s.apply(Event::Said("Good.".into()), 5);
        assert_eq!(s.caption.as_ref().unwrap().text, "Good.");
        s.apply(Event::Tick, 6 + CAPTION_LINGER_MS);
        assert!(s.caption.is_none());
    }

    #[test]
    fn words_that_come_late_do_not_cut_a_subtitle_in_two() {
        let mut s = live();
        s.apply(Event::Heard("What is on".into()), 0);
        s.apply(Event::Said("I see a".into()), 1);
        s.apply(Event::Heard(" the table?".into()), 2);
        s.apply(Event::Said(" cup.".into()), 3);
        assert_eq!(s.caption.as_ref().unwrap().text, "I see a cup.");
        s.apply(Event::Interrupted, 4);
        s.apply(Event::Heard("Wait".into()), 5);
        assert_eq!(s.caption.as_ref().unwrap().text, "Wait");
    }

    #[test]
    fn ending_clears_the_screen_and_keeps_the_reason() {
        let mut s = live();
        s.apply(Event::MicLevel(3.0), 1);
        assert_eq!(s.heard, 1.0);
        s.apply(Event::Ended(Some("No signal".into())), 2);
        assert_eq!((s.link, s.phase, s.heard), (Link::Off, Phase::Idle, 0.0));
        assert!(s.notice.as_ref().unwrap().error);
        s.apply(Event::Connecting, 3);
        assert!(s.notice.is_none());
    }
}
