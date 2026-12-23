//! Notices when the user starts and stops talking. Gemini decides whose turn it is; this only
//! makes the screen react at once and notices when someone talks over the app.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    Started,
    Stopped,
}

const START_MS: u32 = 120;
/// Longer, because what is left of the app's own voice comes in short bursts.
const OVER_VOICE_MS: u32 = 240;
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

    pub fn is_talking(&self) -> bool {
        self.talking
    }

    /// Whoever was talking has finished. What is known about the room stays.
    pub fn forget(&mut self) {
        self.talking = false;
        self.loud_ms = 0;
        self.quiet_ms = 0;
    }

    /// Speech is louder than this.
    pub fn bar(&self) -> f32 {
        self.threshold_db.max(self.room_db + MARGIN_DB)
    }

    pub fn hear(&mut self, level: f32, ms: u32) -> Option<Voice> {
        let loud = level > self.bar();
        if !self.talking {
            // Learn the room quickly when it gets quieter, slowly when it gets louder.
            let k = if level < self.room_db { 0.2 } else { 0.01 };
            self.room_db = (self.room_db + (level - self.room_db) * k).clamp(-80.0, -30.0);
        }
        if !loud {
            self.loud_ms = 0;
        }
        self.count(loud, ms, START_MS)
    }

    /// The app itself is speaking. `loud` says whether somebody else can be heard.
    pub fn hear_over(&mut self, loud: bool, ms: u32) -> Option<Voice> {
        if !loud {
            // A short dip within a word does not start the count again.
            self.loud_ms = self.loud_ms.saturating_sub(ms);
        }
        self.count(loud, ms, OVER_VOICE_MS)
    }

    fn count(&mut self, loud: bool, ms: u32, start: u32) -> Option<Voice> {
        if loud {
            self.quiet_ms = 0;
            self.loud_ms += ms;
            if !self.talking && self.loud_ms >= start {
                self.talking = true;
                return Some(Voice::Started);
            }
        } else if self.talking {
            self.quiet_ms += ms;
            if self.quiet_ms >= STOP_MS {
                self.forget();
                return Some(Voice::Stopped);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(v: &mut VoiceDetector, db: f32, ms: u32) -> Vec<Voice> {
        (0..ms / 40).filter_map(|_| v.hear(db, 40)).collect()
    }

    #[test]
    fn pauses_within_a_sentence_do_not_end_it() {
        let mut v = VoiceDetector::new(-42.0);
        assert!(run(&mut v, -70.0, 1000).is_empty());
        assert_eq!(run(&mut v, -20.0, 400), [Voice::Started]);
        assert!(run(&mut v, -70.0, 400).is_empty());
        assert_eq!(run(&mut v, -70.0, 800), [Voice::Stopped]);
    }

    #[test]
    fn a_click_is_not_speech() {
        let mut v = VoiceDetector::new(-42.0);
        assert!(run(&mut v, -10.0, 80).is_empty());
        assert!(run(&mut v, -70.0, 400).is_empty());
        assert!(run(&mut v, -10.0, 80).is_empty());
    }

    #[test]
    fn over_its_own_voice_a_short_dip_is_forgiven_but_bursts_do_not_add_up() {
        let mut v = VoiceDetector::new(-42.0);
        let mut over = |pattern: &str| -> Vec<Voice> {
            pattern.chars().filter_map(|c| v.hear_over(c == '#', 40)).collect()
        };
        assert!(over("##..###...#..##..####....").is_empty());
        assert_eq!(over("####.###"), [Voice::Started]);
        assert_eq!(over("#..................#"), [Voice::Stopped]);
    }

    #[test]
    fn a_humming_room_stops_counting_as_speech() {
        let mut v = VoiceDetector::new(-42.0);
        v.room_db = -44.0;
        assert!(run(&mut v, -38.0, 4000).is_empty());
        assert_eq!(run(&mut v, -18.0, 400), [Voice::Started]);
    }
}
