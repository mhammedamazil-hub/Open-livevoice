//! Sound in and out.
//!
//! [`dsp`], [`ear`], [`pipeline`] and [`vad`] are plain arithmetic and shared by every platform. The
//! devices behind [`Audio`] and [`Speaker`] are cpal on native targets and Web Audio in a browser.

pub mod dsp;
pub mod ear;
pub mod pipeline;
pub mod vad;

#[cfg(not(target_arch = "wasm32"))]
#[path = "native.rs"]
mod device;
#[cfg(target_arch = "wasm32")]
#[path = "web.rs"]
mod device;
#[cfg(not(target_arch = "wasm32"))]
mod echo;
#[cfg(not(target_arch = "wasm32"))]
mod playback;

#[cfg(not(target_arch = "wasm32"))]
pub use device::ask_for_microphone;
pub use device::{Audio, Speaker};
pub use ear::Ear;
pub use pipeline::{MicChunk, CHUNK_MS};
pub use vad::{Voice, VoiceDetector};

/// The device went away by itself, for example an unplugged headset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lost(pub penlight_core::Device);
