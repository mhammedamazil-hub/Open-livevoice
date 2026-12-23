//! The camera in a browser: a hidden `<video>` whose pictures go straight to the GPU. This is
//! also how Penlight reaches the back camera of a phone.

use crate::{CameraConfig, CameraInfo, Pace, Stage, PHOTO, UPLOAD_EVERY};
use js_sys::{Promise, Reflect, Uint8Array};
use penlight_core::{Device, Error, Picture, Result};
use penlight_rt::{media, now_ms, spawn, Instant};
use penlight_vision::{Gray, Placed, TRACK_EDGE};
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tokio::sync::mpsc;
use wasm_bindgen::{prelude::Closure, JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Blob, CanvasRenderingContext2d, HtmlCanvasElement, HtmlVideoElement, MediaDeviceInfo, MediaDeviceKind,
    MediaStream, MediaStreamTrack,
};

/// Asks for the selfie camera of a phone.
const SELFIE: &str = "facing:user";

type Js<T> = std::result::Result<T, JsValue>;

fn explain(e: JsValue) -> Error {
    let (name, message) = media::explain(&e);
    match name.as_str() {
        "NotAllowedError" | "SecurityError" => Error::Denied(Device::Camera),
        "NotFoundError" | "OverconstrainedError" => Error::Missing(Device::Camera),
        _ if e.is_string() || name == "TypeError" => Error::Unsupported(
            "This page isn't allowed to use a camera. Open Penlight in its own tab, over https.".into(),
        ),
        _ => Error::Hardware(Device::Camera, message),
    }
}

fn element<T: JsCast>(tag: &str) -> Js<T> {
    let document = web_sys::window().and_then(|w| w.document()).ok_or("no document")?;
    Ok(document.create_element(tag)?.unchecked_into())
}

struct Shared {
    video: HtmlVideoElement,
    track: MediaStreamTrack,
    small: (HtmlCanvasElement, CanvasRenderingContext2d),
    stage: Stage,
    config: CameraConfig,
    sending: Cell<bool>,
    uploading: Cell<bool>,
    pace: RefCell<Pace>,
    last_time: Cell<f64>,
    _on_end: Closure<dyn FnMut()>,
}

impl Shared {
    fn size(&self) -> (u32, u32) {
        (self.video.video_width(), self.video.video_height())
    }

    fn see(&self) -> Js<()> {
        let (w, h) = self.size();
        let k = (TRACK_EDGE as f64 / f64::from(w.max(h))).min(1.0);
        let (sw, sh) = ((f64::from(w) * k).round() as u32, (f64::from(h) * k).round() as u32);
        let (canvas, ctx) = &self.small;
        if (canvas.width(), canvas.height()) != (sw, sh) {
            canvas.set_width(sw);
            canvas.set_height(sh);
        }
        ctx.draw_image_with_html_video_element_and_dw_and_dh(&self.video, 0.0, 0.0, sw.into(), sh.into())?;
        let data = ctx.get_image_data(0.0, 0.0, sw.into(), sh.into())?.data();
        let grey = Gray::shrink(sw as usize, sh as usize, &data, 4, TRACK_EDGE);
        self.stage.scene.lock().unwrap().on_frame(grey);
        Ok(())
    }

    /// The picture on screen right now as JPEG. It is copied at once; the browser compresses it
    /// in the background.
    fn picture(&self, edge: u32, quality: u8) -> impl Future<Output = Result<Picture>> + 'static {
        let (w, h) = self.size();
        let at_ms = now_ms();
        let key = self.stage.scene.lock().unwrap().remember(at_ms);
        let copy = || -> Js<HtmlCanvasElement> {
            let k = (f64::from(edge) / f64::from(w.max(h).max(1))).min(1.0);
            let canvas: HtmlCanvasElement = element("canvas")?;
            canvas.set_width((f64::from(w) * k).round() as u32);
            canvas.set_height((f64::from(h) * k).round() as u32);
            let ctx: CanvasRenderingContext2d =
                canvas.get_context("2d")?.ok_or("no canvas")?.unchecked_into();
            ctx.draw_image_with_html_video_element_and_dw_and_dh(
                &self.video,
                0.0,
                0.0,
                canvas.width().into(),
                canvas.height().into(),
            )?;
            Ok(canvas)
        };
        let canvas = copy();
        async move {
            let jpeg = async {
                let canvas = canvas?;
                let blob = JsFuture::from(Promise::new(&mut |done, _| {
                    let cb = Closure::once_into_js(move |b: JsValue| {
                        let _ = done.call1(&JsValue::NULL, &b);
                    });
                    let _ = canvas.to_blob_with_type_and_encoder_options(
                        cb.unchecked_ref(),
                        "image/jpeg",
                        &JsValue::from_f64(f64::from(quality) / 100.0),
                    );
                }))
                .await?;
                let blob: Blob = blob.dyn_into()?;
                let bytes = JsFuture::from(blob.array_buffer()).await?;
                Js::Ok(Uint8Array::new(&bytes).to_vec())
            };
            let jpeg = jpeg.await.map_err(explain)?;
            Ok(Picture { key, at_ms, aspect: w as f32 / h.max(1) as f32, jpeg })
        }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        self.track.set_onended(None);
        self.track.stop();
        self.video.set_src_object(None);
        self.video.remove();
    }
}

/// What the screen needs to paint the current picture.
pub struct WebFrame {
    pub video: HtmlVideoElement,
    pub w: u32,
    pub h: u32,
    pub fresh: bool,
    pub marks: Vec<Placed>,
}

#[derive(Clone, Default)]
pub struct Viewfinder(Rc<RefCell<Option<Rc<Shared>>>>);

impl Viewfinder {
    /// Called once per painted frame. Does the tracking and the uploads for a new picture, so the
    /// marks always belong to the picture they are painted on.
    pub fn look(&self) -> Option<WebFrame> {
        let cam = self.0.borrow().clone()?;
        let (w, h) = cam.size();
        if cam.video.ready_state() < 2 || w == 0 {
            return None;
        }
        let time = cam.video.current_time();
        let fresh = cam.last_time.replace(time) != time;
        if fresh {
            if cam.stage.tracking.load(Ordering::Relaxed) {
                let _ = cam.see();
            }
            let due = cam.sending.get()
                && !cam.uploading.get()
                && cam.pace.borrow_mut().ready(Instant::now(), UPLOAD_EVERY);
            if due {
                cam.uploading.set(true);
                let picture = cam.picture(cam.config.upload_edge, cam.config.upload_quality);
                let cam = cam.clone();
                spawn(async move {
                    if let Ok(p) = picture.await {
                        if cam.sending.get() {
                            cam.stage.pictures.send_replace(Some(Arc::new(p)));
                        }
                    }
                    cam.uploading.set(false);
                });
            }
        }
        let marks = cam.stage.scene.lock().unwrap().placed();
        Some(WebFrame { video: cam.video.clone(), w, h, fresh, marks })
    }
}

pub struct Camera {
    shared: Rc<Shared>,
    view: Viewfinder,
}

impl Camera {
    pub async fn open(
        config: CameraConfig,
        stage: Stage,
        view: Viewfinder,
        lost: mpsc::Sender<Error>,
    ) -> Result<Self> {
        let track = match media::collect("video") {
            Some(t) => t,
            None => {
                let stream = media::request(None, Some(wish(config.id.as_deref()))).await;
                let tracks = stream.map_err(explain)?.get_video_tracks();
                tracks.get(0).dyn_into().map_err(|_| Error::Missing(Device::Camera))?
            }
        };
        let on_end = Closure::<dyn FnMut()>::new(move || {
            let _ = lost.try_send(Error::Lost(Device::Camera));
        });
        track.set_onended(Some(on_end.as_ref().unchecked_ref()));

        let build = || -> Js<_> {
            let video: HtmlVideoElement = element("video")?;
            let stream = MediaStream::new()?;
            stream.add_track(&track);
            video.set_muted(true);
            video.set_attribute("playsinline", "")?;
            video.set_src_object(Some(&stream));
            // Phones only play videos that are part of the page.
            video.set_attribute(
                "style",
                "position:fixed;left:0;top:0;width:2px;height:2px;opacity:0;pointer-events:none",
            )?;
            let document = web_sys::window().and_then(|w| w.document()).ok_or("no document")?;
            document.body().ok_or("no body")?.append_child(&video)?;
            let canvas: HtmlCanvasElement = element("canvas")?;
            let options = media::object(&[("willReadFrequently", true.into())]);
            let ctx = canvas.get_context_with_context_options("2d", &options)?.ok_or("no canvas")?;
            let playing = video.play()?;
            Ok((video, (canvas, ctx.unchecked_into()), playing))
        };
        let (video, small, playing) = build().map_err(explain)?;
        JsFuture::from(playing).await.map_err(explain)?;
        let shared = Rc::new(Shared {
            video,
            track,
            small,
            stage,
            config,
            sending: Cell::new(false),
            uploading: Cell::new(false),
            pace: RefCell::default(),
            last_time: Cell::new(-1.0),
            _on_end: on_end,
        });
        *view.0.borrow_mut() = Some(shared.clone());
        Ok(Self { shared, view })
    }

    pub fn send_pictures(&self, on: bool) {
        self.shared.sending.set(on);
    }

    pub fn photo(&self) -> impl Future<Output = Result<Picture>> + 'static {
        self.shared.picture(PHOTO.0, PHOTO.1)
    }

    fn facing(&self) -> Option<String> {
        Reflect::get(&self.shared.track.get_settings(), &"facingMode".into()).ok()?.as_string()
    }

    pub fn is_selfie(&self) -> bool {
        self.facing().as_deref() == Some("user")
    }

    /// Phones switch between front and back. `Some(id)` is what to ask for next.
    pub fn other_side(&self) -> Option<Option<String>> {
        Some(if self.facing()? == "user" { None } else { Some(SELFIE.into()) })
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        *self.view.0.borrow_mut() = None;
    }
}

/// The browser's description of the camera to open.
pub fn wish(id: Option<&str>) -> JsValue {
    match id {
        None => media::camera_wish(None, "environment"),
        Some(SELFIE) => media::camera_wish(None, "user"),
        Some(id) => media::camera_wish(Some(id), ""),
    }
}

pub async fn list_cameras() -> Vec<CameraInfo> {
    let ask = async {
        let devices = web_sys::window().ok_or("no window")?.navigator().media_devices()?;
        JsFuture::from(devices.enumerate_devices()?).await
    };
    let Ok(list) = ask.await else { return vec![] };
    js_sys::Array::from(&list)
        .iter()
        .map(|d| d.unchecked_into::<MediaDeviceInfo>())
        .filter(|d| d.kind() == MediaDeviceKind::Videoinput && !d.device_id().is_empty())
        .enumerate()
        .map(|(i, d)| CameraInfo {
            id: d.device_id(),
            name: if d.label().is_empty() { format!("Camera {}", i + 1) } else { d.label() },
        })
        .collect()
}
