//! The camera, and what happens to each picture:
//!
//! * the screen gets every one, together with the marks placed for exactly that picture;
//! * the tracker gets a small grey copy while drawing is on;
//! * the AI gets one JPEG a second while a conversation is running, and a sharp photo on request.

#[cfg(not(target_arch = "wasm32"))]
#[path = "native.rs"]
mod device;
#[cfg(target_arch = "wasm32")]
#[path = "web.rs"]
mod device;
#[cfg(not(target_arch = "wasm32"))]
pub mod pixels;

pub use device::*;

use penlight_core::Picture;
use penlight_rt::Instant;
use penlight_vision::Scene;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;

/// The Live API looks at one picture a second at most.
pub const UPLOAD_EVERY: Duration = Duration::from_millis(1000);
/// Longest side and quality of a photo for the second model.
pub const PHOTO: (u32, u8) = (1280, 85);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraInfo {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraConfig {
    /// `None` for the default: the back camera of a phone, the first webcam of a computer.
    pub id: Option<String>,
    pub upload_edge: u32,
    pub upload_quality: u8,
}

/// What the camera shares with the rest of the app.
#[derive(Clone)]
pub struct Stage {
    pub scene: Arc<Mutex<Scene>>,
    /// Follow objects between pictures. Off while drawing is off, to save power.
    pub tracking: Arc<AtomicBool>,
    pub pictures: watch::Sender<Option<Arc<Picture>>>,
}

impl Default for Stage {
    fn default() -> Self {
        Self { scene: Arc::default(), tracking: Arc::default(), pictures: watch::Sender::new(None) }
    }
}

/// Lets something happen at most once per interval.
#[derive(Debug, Clone, Default)]
pub struct Pace(Option<Instant>);

impl Pace {
    pub fn ready(&mut self, now: Instant, every: Duration) -> bool {
        let due = self.0.is_none_or(|last| now.duration_since(last) >= every);
        if due {
            self.0 = Some(now);
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thirty_pictures_a_second_become_one_upload() {
        let start = Instant::now();
        let mut p = Pace::default();
        let sent =
            (0..300).filter(|i| p.ready(start + Duration::from_micros(33_334 * i), UPLOAD_EVERY)).count();
        assert_eq!(sent, 10);
    }
}
