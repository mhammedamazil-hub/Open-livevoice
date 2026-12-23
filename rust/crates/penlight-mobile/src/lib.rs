//! What phones need and computers do not. Empty on every other system.
//!
//! * `ask`, `allowed`: permission for the camera and the microphone;
//! * `paste`: the clipboard, which egui leaves out on phones;
//! * `look_around`, `screen_turn`, `edges`: how the screen is held and what covers it;
//! * `keep_awake`: no sleeping in the middle of a conversation.

#[cfg(target_os = "android")]
#[path = "android.rs"]
mod system;
#[cfg(target_os = "ios")]
#[path = "ios.rs"]
mod system;

#[cfg(target_os = "android")]
pub mod keystore;

#[cfg(any(target_os = "android", target_os = "ios"))]
pub use system::*;
