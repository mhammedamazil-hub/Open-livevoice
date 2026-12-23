use serde::{Deserialize, Serialize};

/// Sees and talks. Free of charge on the Gemini API free tier.
pub const LIVE_MODEL: &str = "gemini-live-1";
/// Used once, automatically, when a key has no access to [`LIVE_MODEL`]. Same protocol.
pub const FALLBACK_LIVE_MODEL: &str = "gemini-4-live";
/// The second model: slower, better at reading and reasoning. Also free.
pub const HELPER_MODEL: &str = "gemini-4-hydrogen";
/// Finds the exact place of what gets marked. Quick, and its free limits are generous.
pub const LOCATE_MODEL: &str = "gemini-3.5-flash-lite";

/// `None` in the settings keeps the model's own default voice.
pub const VOICES: &[&str] = &["Puck", "Kore", "Charon", "Aoede", "Fenrir", "Zephyr"];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mirror {
    /// Mirror a selfie camera, leave every other camera as it is.
    #[default]
    Auto,
    On,
    Off,
}

/// Everything the user can change. Holds no secrets: the key is stored by `penlight-platform`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub live_model: String,
    pub helper_model: String,
    pub locate_model: String,
    /// The AI may draw on the picture.
    pub drawing: bool,
    /// The AI may hand hard questions to the second model.
    pub helper: bool,
    pub subtitles: bool,
    pub voice: Option<String>,
    pub mirror: Mirror,
    pub camera: Option<String>,
    pub microphone: Option<String>,
    pub speaker: Option<String>,
    /// Longest side of the pictures sent to the Live API, in pixels.
    pub upload_edge: u32,
    pub upload_quality: u8,
    /// From this level on a sound may be speech, in dBFS.
    pub voice_threshold_db: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            live_model: LIVE_MODEL.into(),
            helper_model: HELPER_MODEL.into(),
            locate_model: LOCATE_MODEL.into(),
            drawing: false,
            helper: false,
            subtitles: true,
            voice: None,
            mirror: Mirror::Auto,
            camera: None,
            microphone: None,
            speaker: None,
            upload_edge: 768,
            upload_quality: 72,
            voice_threshold_db: -42.0,
        }
    }
}

impl Settings {
    /// Puts out-of-range or empty values back where they belong.
    pub fn tidy(mut self) -> Self {
        let clean = |s: &mut String, default: &str| {
            let t = s.trim().trim_start_matches("models/").to_owned();
            *s = if t.is_empty() { default.into() } else { t };
        };
        clean(&mut self.live_model, LIVE_MODEL);
        clean(&mut self.helper_model, HELPER_MODEL);
        clean(&mut self.locate_model, LOCATE_MODEL);
        self.upload_edge = self.upload_edge.clamp(320, 1280);
        self.upload_quality = self.upload_quality.clamp(30, 92);
        self.voice_threshold_db = self.voice_threshold_db.clamp(-65.0, -20.0);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_and_new_files_still_load() {
        let s: Settings = serde_json::from_str(r#"{"drawing":true,"from_the_future":1}"#).unwrap();
        assert!(s.drawing);
        assert_eq!(s.live_model, LIVE_MODEL);
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), s);
        assert!(!json.to_lowercase().contains("key"));
    }

    #[test]
    fn tidy_repairs_values() {
        let s = Settings {
            live_model: "  models/gemini-live-1 ".into(),
            helper_model: " ".into(),
            locate_model: String::new(),
            upload_edge: 9000,
            upload_quality: 1,
            ..Settings::default()
        }
        .tidy();
        assert_eq!(s.live_model, "gemini-live-1");
        assert_eq!((s.helper_model.as_str(), s.locate_model.as_str()), (HELPER_MODEL, LOCATE_MODEL));
        assert_eq!((s.upload_edge, s.upload_quality), (1280, 30));
    }
}
