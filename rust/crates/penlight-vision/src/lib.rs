//! Keeps drawn marks attached to real objects while the camera moves.
//!
//! The AI answers a second or two after it saw a picture, and by then the camera has moved. So:
//!
//! 1. About 150 corners are followed from frame to frame ([`flow`], pyramidal Lucas-Kanade with a
//!    forward-backward check).
//! 2. Every picture sent to the AI becomes a *key*: where each corner was in that picture.
//! 3. A mark arrives in the coordinates of its key. The corners around it, then and now, give the
//!    rotation, zoom and shift ([`motion`], RANSAC) that carries the mark to the current picture.
//! 4. When its corners leave the view, the mark rides along with the overall camera motion, and a
//!    small patch of the original picture is used to snap it back once the object returns.
//!
//! Everything runs on a 320-pixel grey image, on the CPU, with no model and no GPU.

pub mod flow;
pub mod gray;
pub mod motion;
mod patch;
pub mod scene;

pub use gray::{Gray, Pyramid};
pub use scene::{Placed, Scene};

/// Longest side of the image the tracker works on.
pub const TRACK_EDGE: usize = 320;
