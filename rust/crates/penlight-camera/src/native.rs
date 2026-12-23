//! Cameras on computers and phones, read on a thread of their own.

use crate::pixels::{Raw, Rgba};
use crate::{CameraConfig, CameraInfo, Pace, Stage, PHOTO, UPLOAD_EVERY};
use penlight_core::{Device, Error, Picture, Result};
use penlight_rt::{now_ms, Instant};
use penlight_vision::{Gray, Placed, TRACK_EDGE};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc as requests, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

/// Something that delivers pictures. `next` waits for the next one.
pub trait Source {
    fn next(&mut self) -> Result<Raw>;

    /// Points at the user. Computers do not say which way a webcam points.
    fn is_selfie(&self) -> bool {
        false
    }

    /// The system has taken the camera for now, because the app is in the background or another one
    /// uses it. It comes back by itself, so this does not count as a failure.
    fn is_away(&self) -> bool {
        false
    }
}

/// Opens a camera by id. Runs on the camera thread, so a source need not be `Send`.
pub type Opener = Arc<dyn Fn(Option<&str>) -> Result<Box<dyn Source>> + Send + Sync>;

/// One picture for the screen, with the marks placed for exactly this picture.
pub struct VideoFrame {
    pub seq: u64,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    pub marks: Vec<Placed>,
}

/// Where the screen finds the newest picture.
#[derive(Clone, Default)]
pub struct Viewfinder(Arc<Mutex<Option<Arc<VideoFrame>>>>);

impl Viewfinder {
    pub fn latest(&self) -> Option<Arc<VideoFrame>> {
        self.0.lock().unwrap().clone()
    }

    fn show(&self, frame: VideoFrame) -> Option<Vec<u8>> {
        let old = self.0.lock().unwrap().replace(Arc::new(frame))?;
        // Usually nobody holds the old picture any more and its memory can be used again.
        Arc::try_unwrap(old).ok().map(|f| f.rgba)
    }

    fn clear(&self) {
        *self.0.lock().unwrap() = None;
    }
}

pub struct Camera {
    stop: Arc<AtomicBool>,
    sending: Arc<AtomicBool>,
    photos: requests::Sender<oneshot::Sender<Result<Picture>>>,
    thread: Option<JoinHandle<()>>,
    view: Viewfinder,
    selfie: bool,
}

impl Camera {
    pub async fn open(
        config: CameraConfig,
        stage: Stage,
        view: Viewfinder,
        opener: Opener,
        lost: mpsc::Sender<Error>,
    ) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let sending = Arc::new(AtomicBool::new(false));
        let (photos, wanted) = requests::channel();
        let (opened, result) = oneshot::channel();
        let (stop2, sending2, view2) = (stop.clone(), sending.clone(), view.clone());
        let thread = std::thread::Builder::new()
            .name("penlight-camera".into())
            .spawn(move || {
                let mut source = match opener(config.id.as_deref()) {
                    Ok(s) => {
                        let _ = opened.send(Ok(s.is_selfie()));
                        s
                    }
                    Err(e) => {
                        let _ = opened.send(Err(e));
                        return;
                    }
                };
                let shoot = Shoot { config, stage, view: view2, sending: sending2, wanted };
                if let Err(e) = shoot.run(&mut *source, &stop2) {
                    let _ = lost.blocking_send(e);
                }
            })
            .map_err(|e| Error::Hardware(Device::Camera, e.to_string()))?;
        let selfie = result.await.unwrap_or(Err(Error::Missing(Device::Camera)))?;
        Ok(Self { stop, sending, photos, thread: Some(thread), view, selfie })
    }

    /// Sends the AI a picture every second, or stops doing so.
    pub fn send_pictures(&self, on: bool) {
        self.sending.store(on, Ordering::Relaxed);
    }

    /// A sharp photo of what the camera sees now.
    pub fn photo(&self) -> impl std::future::Future<Output = Result<Picture>> + Send + 'static {
        let (tx, rx) = oneshot::channel();
        let _ = self.photos.send(tx);
        async move { rx.await.unwrap_or(Err(Error::Lost(Device::Camera))) }
    }

    pub fn is_selfie(&self) -> bool {
        self.selfie
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.view.clear();
    }
}

struct Shoot {
    config: CameraConfig,
    stage: Stage,
    view: Viewfinder,
    sending: Arc<AtomicBool>,
    wanted: requests::Receiver<oneshot::Sender<Result<Picture>>>,
}

impl Shoot {
    fn picture(&self, img: &Rgba, edge: u32, quality: u8) -> Result<Picture> {
        let at_ms = now_ms();
        let key = self.stage.scene.lock().unwrap().remember(at_ms);
        Ok(Picture { key, at_ms, aspect: img.aspect(), jpeg: img.within(edge).jpeg(quality)? })
    }

    fn run(self, source: &mut dyn Source, stop: &AtomicBool) -> Result<()> {
        let mut upload = Pace::default();
        let mut memory = vec![];
        let (mut seq, mut failures) = (0, 0);
        while !stop.load(Ordering::Relaxed) {
            let img = match source.next().and_then(|raw| raw.to_rgba(std::mem::take(&mut memory))) {
                Ok(img) => img,
                Err(_) if source.is_away() => {
                    failures = 0;
                    std::thread::sleep(Duration::from_millis(250));
                    continue;
                }
                Err(e) => {
                    failures += 1;
                    tracing::debug!("camera: {e}");
                    if failures > 12 {
                        return Err(Error::Lost(Device::Camera));
                    }
                    std::thread::sleep(Duration::from_millis(40));
                    continue;
                }
            };
            failures = 0;
            let marks = {
                let mut scene = self.stage.scene.lock().unwrap();
                if self.stage.tracking.load(Ordering::Relaxed) {
                    let (w, h) = (img.w as usize, img.h as usize);
                    scene.on_frame(Gray::shrink(w, h, &img.px, 4, TRACK_EDGE));
                }
                scene.placed()
            };
            if self.sending.load(Ordering::Relaxed) && upload.ready(Instant::now(), UPLOAD_EVERY) {
                match self.picture(&img, self.config.upload_edge, self.config.upload_quality) {
                    Ok(p) => {
                        self.stage.pictures.send_replace(Some(Arc::new(p)));
                    }
                    Err(e) => tracing::warn!("{e}"),
                }
            }
            while let Ok(reply) = self.wanted.try_recv() {
                let _ = reply.send(self.picture(&img, PHOTO.0, PHOTO.1));
            }
            seq += 1;
            let frame = VideoFrame { seq, w: img.w, h: img.h, rgba: img.px, marks };
            memory = self.view.show(frame).unwrap_or_default();
        }
        Ok(())
    }
}

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
mod webcam {
    use super::*;
    use crate::pixels::Format;
    use nokhwa::pixel_format::RgbFormat;
    use nokhwa::utils::{
        ApiBackend, CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType, Resolution,
    };

    struct Webcam(nokhwa::Camera);

    impl Drop for Webcam {
        fn drop(&mut self) {
            let _ = self.0.stop_stream();
        }
    }

    impl Source for Webcam {
        fn next(&mut self) -> Result<Raw> {
            let f = self.0.camera_format();
            let format = match f.format() {
                FrameFormat::MJPEG => Format::Mjpeg,
                FrameFormat::YUYV => Format::Yuyv,
                FrameFormat::NV12 => Format::Nv12,
                FrameFormat::GRAY => Format::Gray,
                FrameFormat::RAWRGB => Format::Rgb,
                other => return Err(Error::Hardware(Device::Camera, format!("{other:?} pictures"))),
            };
            let data = self.0.frame_raw().map_err(explain)?.into_owned();
            Ok(Raw { w: f.resolution().width(), h: f.resolution().height(), format, data })
        }
    }

    fn explain(e: nokhwa::NokhwaError) -> Error {
        let text = e.to_string();
        let t = text.to_lowercase();
        if t.contains("permission") || t.contains("denied") || t.contains("authoriz") {
            Error::Denied(Device::Camera)
        } else {
            Error::Hardware(Device::Camera, text)
        }
    }

    pub fn list() -> Vec<CameraInfo> {
        let found = nokhwa::query(ApiBackend::Auto).unwrap_or_default();
        found
            .iter()
            .enumerate()
            .map(|(i, c)| CameraInfo {
                id: c.index().as_index().unwrap_or(i as u32).to_string(),
                name: c.human_name(),
            })
            .collect()
    }

    pub fn open(id: Option<&str>) -> Result<Box<dyn Source>> {
        ask_macos()?;
        let cameras = list();
        let wanted = id.filter(|id| cameras.iter().any(|c| c.id == *id));
        let index = wanted.or(cameras.first().map(|c| c.id.as_str()));
        let index = index.and_then(|i| i.parse().ok()).ok_or(Error::Missing(Device::Camera))?;
        // 720p JPEG is what nearly every webcam offers at full speed.
        let wish = CameraFormat::new(Resolution::new(1280, 720), FrameFormat::MJPEG, 30);
        let wish = RequestedFormat::new::<RgbFormat>(RequestedFormatType::Closest(wish));
        let mut camera = nokhwa::Camera::new(CameraIndex::Index(index), wish).map_err(explain)?;
        camera.open_stream().map_err(explain)?;
        Ok(Box::new(Webcam(camera)))
    }

    /// macOS wants to be asked before the first picture.
    fn ask_macos() -> Result<()> {
        #[cfg(target_os = "macos")]
        if !nokhwa::nokhwa_check() {
            let (tx, rx) = requests::channel();
            nokhwa::nokhwa_initialize(move |ok| {
                let _ = tx.send(ok);
            });
            if rx.recv_timeout(Duration::from_secs(60)) != Ok(true) {
                return Err(Error::Denied(Device::Camera));
            }
        }
        Ok(())
    }
}

#[cfg(target_os = "android")]
#[path = "android.rs"]
mod webcam;
#[cfg(target_os = "ios")]
#[path = "ios.rs"]
mod webcam;

#[cfg(not(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "android",
    target_os = "ios"
)))]
mod webcam {
    use super::*;

    pub fn list() -> Vec<CameraInfo> {
        vec![]
    }
    pub fn open(_: Option<&str>) -> Result<Box<dyn Source>> {
        Err(Error::Unsupported(
            "Penlight can't use the camera on this system yet. Open it in a browser instead: it works there."
                .into(),
        ))
    }
}

/// The cameras of this computer or phone.
pub fn system_cameras() -> Opener {
    Arc::new(webcam::open)
}

pub async fn list_cameras() -> Vec<CameraInfo> {
    let (tx, rx) = oneshot::channel();
    std::thread::spawn(move || tx.send(webcam::list()));
    rx.await.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixels::Format;

    /// Delivers grey pictures quickly, then fails if told to.
    struct Fake {
        left: u32,
        closed: Arc<AtomicBool>,
        away: bool,
    }
    impl Source for Fake {
        fn next(&mut self) -> Result<Raw> {
            std::thread::sleep(Duration::from_millis(3));
            self.left = self.left.checked_sub(1).ok_or(Error::Lost(Device::Camera))?;
            Ok(Raw { w: 1280, h: 720, format: Format::Gray, data: vec![90; 1280 * 720] })
        }
        fn is_selfie(&self) -> bool {
            true
        }
        fn is_away(&self) -> bool {
            self.away
        }
    }
    impl Drop for Fake {
        fn drop(&mut self) {
            self.closed.store(true, Ordering::SeqCst);
        }
    }

    async fn open(
        left: u32,
        away: bool,
    ) -> (Camera, Stage, Viewfinder, mpsc::Receiver<Error>, Arc<AtomicBool>) {
        let closed = Arc::new(AtomicBool::new(false));
        let (stage, view, (tx, rx)) = (Stage::default(), Viewfinder::default(), mpsc::channel(4));
        let flag = closed.clone();
        let opener: Opener =
            Arc::new(move |_| Ok(Box::new(Fake { left, closed: flag.clone(), away }) as Box<dyn Source>));
        let config = CameraConfig { id: None, upload_edge: 768, upload_quality: 70 };
        let camera = Camera::open(config, stage.clone(), view.clone(), opener, tx).await.unwrap();
        (camera, stage, view, rx, closed)
    }

    #[tokio::test]
    async fn shows_sends_photographs_and_lets_go() {
        let (camera, stage, view, _rx, closed) = open(u32::MAX, false).await;
        assert!(camera.is_selfie());
        stage.tracking.store(true, Ordering::Relaxed);
        let mut pictures = stage.pictures.subscribe();
        assert!(pictures.borrow().is_none(), "nothing leaves before a conversation starts");
        camera.send_pictures(true);
        pictures.changed().await.unwrap();
        let sent = pictures.borrow().clone().unwrap();
        assert_eq!(&sent.jpeg[..2], &[0xff, 0xd8]);
        assert!((sent.aspect - 16.0 / 9.0).abs() < 1e-3);
        let photo = camera.photo().await.unwrap();
        assert!(photo.key > sent.key);
        while view.latest().is_none() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let shown = view.latest().unwrap();
        assert_eq!((shown.w, shown.h), (1280, 720));
        drop(camera);
        assert!(closed.load(Ordering::SeqCst), "device released");
        assert!(view.latest().is_none(), "screen cleared");
    }

    #[tokio::test]
    async fn reports_an_unplugged_camera() {
        let (_camera, _stage, _view, mut rx, _closed) = open(3, false).await;
        assert_eq!(rx.recv().await, Some(Error::Lost(Device::Camera)));
    }

    #[tokio::test]
    async fn waits_for_a_camera_the_system_has_taken() {
        let (_camera, _stage, _view, mut rx, _closed) = open(3, true).await;
        let complaint = tokio::time::timeout(Duration::from_millis(900), rx.recv()).await;
        assert!(complaint.is_err(), "not reported as unplugged");
    }

    #[tokio::test]
    async fn reports_a_camera_that_does_not_open() {
        let opener: Opener = Arc::new(|_| Err(Error::Denied(Device::Camera)));
        let config = CameraConfig { id: None, upload_edge: 768, upload_quality: 70 };
        let (tx, _rx) = mpsc::channel(1);
        let r = Camera::open(config, Stage::default(), Viewfinder::default(), opener, tx).await;
        assert_eq!(r.err(), Some(Error::Denied(Device::Camera)));
    }
}
