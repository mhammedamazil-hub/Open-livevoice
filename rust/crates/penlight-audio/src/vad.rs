//! Notices when the user starts and stops talking. Gemini decides whose turn it is; this only
//! makes the screen react at once and silences the speaker the moment someone interrupts.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    Started,
    Stopped,
}

const START_MS: u32 = 120;
const STOP_MS: u32 = 700;
/// Speech has to stand out from the room by this much.
const MARGIN_DB: f32 = 10.0;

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

    pub fn reset(&mut self) {
        *self = Self::new(self.threshold_db);
    }

    /// `extra_db` raises the bar while the speaker is playing, so it does not interrupt itself.
    pub fn hear(&mut self, level: f32, ms: u32, extra_db: f32) -> Option<Voice> {
        let bar = self.threshold_db.max(self.room_db + MARGIN_DB) + extra_db;
        if !self.talking {
            // Learn the room quickly when it gets quieter, slowly when it gets louder.
            let k = if level < self.room_db { 0.2 } else { 0.01 };
            self.room_db = (self.room_db + (level - self.room_db) * k).clamp(-80.0, -30.0);
        }
        if level > bar {
            self.quiet_ms = 0;
            self.loud_ms += ms;
            if !self.talking && self.loud_ms >= START_MS {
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

    fn run(v: &mut VoiceDetector, db: f32, ms: u32, extra: f32) -> Vec<Voice> {
        (0..ms / 40).filter_map(|_| v.hear(db, 40, extra)).collect()
    }

    #[test]
    fn pauses_within_a_sentence_do_not_end_it() {
        let mut v = VoiceDetector::new(-42.0);
        assert!(run(&mut v, -70.0, 1000, 0.0).is_empty());
        assert_eq!(run(&mut v, -20.0, 400, 0.0), [Voice::Started]);
        assert!(run(&mut v, -70.0, 400, 0.0).is_empty());
        assert_eq!(run(&mut v, -70.0, 800, 0.0), [Voice::Stopped]);
    }

    #[test]
    fn ignores_clicks_and_its_own_voice_but_not_an_interruption() {
        let mut v = VoiceDetector::new(-42.0);
        assert!(run(&mut v, -10.0, 40, 0.0).is_empty());
        assert!(run(&mut v, -30.0, 400, 18.0).is_empty());
        assert_eq!(run(&mut v, -10.0, 400, 18.0), [Voice::Started]);
    }

    #[test]
    fn a_humming_room_stops_counting_as_speech() {
        let mut v = VoiceDetector::new(-42.0);
        v.room_db = -44.0;
        assert!(run(&mut v, -38.0, 4000, 0.0).is_empty());
        assert_eq!(run(&mut v, -18.0, 400, 0.0), [Voice::Started]);
    }
}
