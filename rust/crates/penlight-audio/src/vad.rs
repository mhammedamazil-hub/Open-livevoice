//! Notices when the user starts and stops talking. Gemini decides whose turn it is; this only
//! makes the screen react at once and notices when someone talks over the app.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    Started,
    Stopped,
}

const START_MS: u32 = 120;
const STOP_MS: u32 = 700;
/// Speech has to stand out from the room by this much.
const MARGIN_DB: f32 = 10.0;
/// While the app is speaking, a remainder of its own voice is left. People are clearly louder
/// than that, and for longer.
const OVER_VOICE_DB: f32 = 6.0;
const OVER_VOICE_MS: u32 = 160;

#[derive(Debug, Clone)]
pub struct VoiceDetector {
    pub threshold_db: f32,
    room_db: f32,
    talking: bool,
    loud_ms: u32,
    quiet_ms: u32,
}

impl VoiceDetector {
    pub fn new(threshold_db: f32) -> Self {
        Self { threshold_db, room_db: -70.0, talking: false, loud_ms: 0, quiet_ms: 0 }
    }

    pub fn is_talking(&self) -> bool {
        self.talking
    }

    /// The last piece of sound was loud enough for speech.
    pub fn is_loud(&self) -> bool {
        self.loud_ms > 0
    }

    /// Whoever was talking has finished. What is known about the room stays.
    pub fn forget(&mut self) {
        self.talking = false;
        self.loud_ms = 0;
        self.quiet_ms = 0;
    }

    /// `over_voice`: the app itself is speaking.
    pub fn hear(&mut self, level: f32, ms: u32, over_voice: bool) -> Option<Voice> {
        let bar = self.threshold_db.max(self.room_db + MARGIN_DB);
        let (bar, start) =
            if over_voice { (bar + OVER_VOICE_DB, OVER_VOICE_MS) } else { (bar, START_MS) };
        if !self.talking && !over_voice {
            // Learn the room quickly when it gets quieter, slowly when it gets louder.
            let k = if level < self.room_db { 0.2 } else { 0.01 };
            self.room_db = (self.room_db + (level - self.room_db) * k).clamp(-80.0, -30.0);
        }
        if level > bar {
            self.quiet_ms = 0;
            self.loud_ms += ms;
            if !self.talking && self.loud_ms >= start {
                self.talking = true;
                return Some(Voice::Started);
            }
        } else {
            self.loud_ms = 0;
            if self.talking {
                self.quiet_ms += ms;
                if self.quiet_ms >= STOP_MS {
                    self.talking = false;
                    self.quiet_ms = 0;
                    return Some(Voice::Stopped);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(v: &mut VoiceDetector, db: f32, ms: u32, over_voice: bool) -> Vec<Voice> {
        (0..ms / 40).filter_map(|_| v.hear(db, 40, over_voice)).collect()
    }

    #[test]
    fn pauses_within_a_sentence_do_not_end_it() {
        let mut v = VoiceDetector::new(-42.0);
        assert!(run(&mut v, -70.0, 1000, false).is_empty());
        assert_eq!(run(&mut v, -20.0, 400, false), [Voice::Started]);
        assert!(run(&mut v, -70.0, 400, false).is_empty());
        assert_eq!(run(&mut v, -70.0, 800, false), [Voice::Stopped]);
    }

    #[test]
    fn ignores_clicks_and_what_is_left_of_its_own_voice_but_not_an_interruption() {
        let mut v = VoiceDetector::new(-42.0);
        assert!(run(&mut v, -10.0, 40, false).is_empty());
        assert!(run(&mut v, -38.0, 400, true).is_empty());
        assert_eq!(run(&mut v, -25.0, 400, true), [Voice::Started]);
        v.forget();
        assert!(!v.is_talking() && !v.is_loud());
    }

    #[test]
    fn a_humming_room_stops_counting_as_speech() {
        let mut v = VoiceDetector::new(-42.0);
        v.room_db = -44.0;
        assert!(run(&mut v, -38.0, 4000, false).is_empty());
        assert_eq!(run(&mut v, -18.0, 400, false), [Voice::Started]);
    }
}
