//! Decides which sound goes to Gemini.
//!
//! Usually all of it. While the app itself is speaking, the microphone hears that too, and Gemini
//! would take its own voice for somebody interrupting it and stop in the middle of a word. So
//! Gemini gets silence then, until someone clearly talks over the app. Whether that really was an
//! interruption is for Gemini to say: nothing is cut off here.

use crate::{MicChunk, Voice, VoiceDetector, CHUNK_MS};
use std::collections::VecDeque;

/// Pieces from just before an interruption was noticed, so that its first word is not lost.
const BEFORE: usize = 12;
/// The app's voice, 0..=1, from where on it must be audible to the microphone.
const AUDIBLE: f32 = 0.25;
/// Echo cancellation needs a moment to learn the room. It has, once the app could speak for this
/// long without being heard. Until then, any sound over its voice might be its own.
const PROOF_MS: i32 = 800;
const MOST_PROOF_MS: i32 = 1500;

pub struct Heard {
    pub voice: Option<Voice>,
    /// For Gemini, in order.
    pub send: Vec<Vec<u8>>,
}

pub struct Ear {
    voice: VoiceDetector,
    /// Someone is talking over the app.
    open: bool,
    proof_ms: i32,
    trusted: bool,
    before: VecDeque<Vec<u8>>,
}

impl Ear {
    pub fn new(threshold_db: f32) -> Self {
        Self {
            voice: VoiceDetector::new(threshold_db),
            open: false,
            proof_ms: 0,
            trusted: false,
            before: VecDeque::new(),
        }
    }

    pub fn set_threshold(&mut self, db: f32) {
        self.voice.threshold_db = db;
    }

    /// Another microphone or loudspeaker: everything learned so far is worthless.
    pub fn start_over(&mut self) {
        *self = Self::new(self.voice.threshold_db);
    }

    /// The app starts to speak.
    pub fn answer_begins(&mut self) {
        self.voice.forget();
        self.open = false;
        self.before.clear();
    }

    pub fn someone_talks(&self) -> bool {
        self.voice.is_talking()
    }

    /// `own` is the level of the app's own voice, 0..=1, while it is speaking.
    pub fn hear(&mut self, chunk: MicChunk, own: Option<f32>) -> Heard {
        let voice = self.voice.hear(chunk.level, CHUNK_MS, own.is_some());
        let Some(own) = own else {
            self.open = false;
            self.before.clear();
            return Heard { voice, send: vec![chunk.pcm] };
        };
        if self.open {
            self.open = voice != Some(Voice::Stopped);
            return Heard { voice, send: vec![chunk.pcm] };
        }
        if own > AUDIBLE {
            let step = CHUNK_MS as i32 * if self.voice.is_loud() { -3 } else { 1 };
            self.proof_ms = (self.proof_ms + step).clamp(0, MOST_PROOF_MS);
            self.trusted = if self.trusted { self.proof_ms > 0 } else { self.proof_ms >= PROOF_MS };
        }
        if voice == Some(Voice::Started) {
            if self.trusted {
                self.open = true;
                let mut send: Vec<_> = self.before.drain(..).collect();
                send.push(chunk.pcm);
                return Heard { voice, send };
            }
            self.voice.forget();
        }
        let silence = vec![0; chunk.pcm.len()];
        self.before.push_back(chunk.pcm);
        if self.before.len() > BEFORE {
            self.before.pop_front();
        }
        Heard { voice: None, send: vec![silence] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(level: f32) -> MicChunk {
        MicChunk { pcm: vec![1, 2], level }
    }

    /// Feeds `ms` of sound and returns how many real pieces went out.
    fn feed(e: &mut Ear, level: f32, ms: u32, own: Option<f32>) -> usize {
        (0..ms / CHUNK_MS)
            .map(|_| e.hear(chunk(level), own).send.iter().filter(|p| **p == [1, 2]).count())
            .sum()
    }

    #[test]
    fn everything_goes_out_while_the_app_is_quiet() {
        let mut e = Ear::new(-42.0);
        assert_eq!(feed(&mut e, -70.0, 400, None), 10);
        assert_eq!(feed(&mut e, -20.0, 400, None), 10);
        assert!(e.someone_talks());
    }

    #[test]
    fn its_own_voice_stays_in_until_the_echo_is_known_to_be_gone() {
        let mut e = Ear::new(-42.0);
        e.answer_begins();
        // Nothing is cancelled: loud words, short gaps.
        for _ in 0..40 {
            assert_eq!(feed(&mut e, -18.0, 400, Some(0.8)), 0);
            assert_eq!(feed(&mut e, -60.0, 160, Some(0.8)), 0);
        }
        // Then the canceller has learned the room, and someone talks over the app.
        assert_eq!(feed(&mut e, -60.0, 1600, Some(0.8)), 0);
        let through = feed(&mut e, -25.0, 400, Some(0.8));
        assert!(through >= BEFORE, "with the beginning of the first word: {through}");
        assert!(e.someone_talks());
    }

    #[test]
    fn it_listens_again_when_the_interruption_is_over() {
        let mut e = Ear::new(-42.0);
        e.answer_begins();
        feed(&mut e, -70.0, 2000, Some(0.8));
        assert!(feed(&mut e, -25.0, 600, Some(0.8)) > 0);
        feed(&mut e, -70.0, 1000, Some(0.8));
        assert_eq!(feed(&mut e, -70.0, 400, Some(0.8)), 0, "silence again while it goes on speaking");
    }

    #[test]
    fn a_click_does_not_count() {
        let mut e = Ear::new(-42.0);
        e.answer_begins();
        feed(&mut e, -70.0, 2000, Some(0.8));
        assert_eq!(feed(&mut e, -10.0, 80, Some(0.8)), 0);
        assert_eq!(feed(&mut e, -70.0, 400, Some(0.8)), 0);
    }
}
