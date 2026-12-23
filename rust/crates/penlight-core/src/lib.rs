//! Types every other crate agrees on. No I/O and no platform code, so all of it is unit-tested.

pub mod apikey;
pub mod error;
pub mod geom;
pub mod marks;
pub mod settings;
pub mod state;

pub use apikey::ApiKey;
pub use error::{Device, Error, Result};
pub use geom::{Area, Sim2, P2};
pub use marks::{parse_marks, Ink, Mark, MarkKind, MAX_MARKS};
pub use settings::{Mirror, Settings, FALLBACK_LIVE_MODEL, HELPER_MODEL, LIVE_MODEL, VOICES};
pub use state::{AppState, Caption, Event, Lens, Link, Note, Notice, Phase, Who};

/// Microphone audio is sent to the Live API as 16 kHz mono PCM16.
pub const MIC_RATE: u32 = 16_000;

/// A picture on its way to the AI.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// Lets the tracker find the moment it was taken again.
    pub key: u64,
    pub at_ms: u64,
    /// Width divided by height.
    pub aspect: f32,
    pub jpeg: Vec<u8>,
}
