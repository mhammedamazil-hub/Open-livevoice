//! Camera and microphone access in the browser.
//!
//! Asking for both at once gives the user a single permission prompt. The tracks wait here until
//! the camera and audio crates collect them.

use js_sys::{Object, Reflect};
use std::cell::RefCell;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{MediaStream, MediaStreamConstraints, MediaStreamTrack};

thread_local! {
    static WAITING: RefCell<Vec<MediaStreamTrack>> = const { RefCell::new(Vec::new()) };
}

pub fn object(fields: &[(&str, JsValue)]) -> JsValue {
    let o = Object::new();
    for (k, v) in fields {
        let _ = Reflect::set(&o, &JsValue::from_str(k), v);
    }
    o.into()
}

/// Echo cancellation comes from the browser, so speakers work without headphones here.
pub fn microphone_wish() -> JsValue {
    object(&[
        ("echoCancellation", true.into()),
        ("noiseSuppression", true.into()),
        ("autoGainControl", true.into()),
        ("channelCount", object(&[("ideal", 1.into())])),
    ])
}

/// `device` picks a camera by id; otherwise `facing` is `environment` (back) or `user` (selfie).
pub fn camera_wish(device: Option<&str>, facing: &str) -> JsValue {
    let ideal = |v: JsValue| object(&[("ideal", v)]);
    let pick = match device {
        Some(id) => ("deviceId", object(&[("exact", id.into())])),
        None => ("facingMode", ideal(facing.into())),
    };
    object(&[
        pick,
        ("width", ideal(1280.into())),
        ("height", ideal(720.into())),
        ("frameRate", ideal(30.into())),
    ])
}

pub async fn request(audio: Option<JsValue>, video: Option<JsValue>) -> Result<MediaStream, JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    // Missing on plain http pages: browsers only offer cameras to secure origins.
    let devices = window.navigator().media_devices()?;
    let wish = MediaStreamConstraints::new();
    wish.set_audio(&audio.unwrap_or(JsValue::FALSE));
    wish.set_video(&video.unwrap_or(JsValue::FALSE));
    let stream = JsFuture::from(devices.get_user_media_with_constraints(&wish)?).await?;
    Ok(stream.unchecked_into())
}

/// One prompt for both devices. Failure is not reported here: each device is asked for again on
/// its own, and that answer says which of the two is the problem.
pub async fn ask_for_both(camera: JsValue) {
    if let Ok(stream) = request(Some(microphone_wish()), Some(camera)).await {
        let tracks = stream.get_tracks().iter().map(|t| t.unchecked_into()).collect();
        WAITING.with(|w| *w.borrow_mut() = tracks);
    }
}

/// Takes a waiting track of `kind` (`audio` or `video`).
pub fn collect(kind: &str) -> Option<MediaStreamTrack> {
    WAITING.with(|w| {
        let mut w = w.borrow_mut();
        let i = w.iter().position(|t| t.kind() == kind)?;
        Some(w.remove(i))
    })
}

/// The DOM name of an error (`NotAllowedError`, …) and its message.
pub fn explain(e: &JsValue) -> (String, String) {
    let get =
        |k: &str| Reflect::get(e, &JsValue::from_str(k)).ok().and_then(|v| v.as_string()).unwrap_or_default();
    (get("name"), get("message"))
}
