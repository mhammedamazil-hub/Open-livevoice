//! The cameras of an Android phone, through the NDK's camera API.
//!
//! The camera writes into an image reader. The reader tells a channel about each picture, and
//! `next` waits on that channel, copies the newest one and turns it upright.

use super::*;
use crate::pixels::{best_size, upright, Plane};
use ndk_sys as ffi;
use std::ffi::{c_int, c_void, CStr, CString};
use std::ptr::null_mut;

#[link(name = "camera2ndk")]
extern "C" {}

/// Pictures the reader holds at most: one being read, one being written, one waiting.
const HELD: i32 = 3;

fn trouble(what: &str, code: c_int) -> Error {
    if code == ffi::camera_status_t::ACAMERA_ERROR_PERMISSION_DENIED.0 {
        Error::Denied(Device::Camera)
    } else {
        Error::Hardware(Device::Camera, format!("{what}: error {code}"))
    }
}

fn ok(s: ffi::camera_status_t, what: &str) -> Result<()> {
    if s.0 == 0 {
        Ok(())
    } else {
        Err(trouble(what, s.0))
    }
}

struct Manager(*mut ffi::ACameraManager);

impl Manager {
    fn new() -> Self {
        // SAFETY: no preconditions. Android 7 and later always return a manager.
        Self(unsafe { ffi::ACameraManager_create() })
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        // SAFETY: made by `new` and used by nobody else.
        unsafe { ffi::ACameraManager_delete(self.0) }
    }
}

struct Lens {
    id: CString,
    selfie: bool,
    /// Degrees between the sensor and the upright phone.
    mounted: u32,
    size: (i32, i32),
    /// Can keep moving things sharp.
    refocuses: bool,
}

/// The first camera on each side. Phones list more, but some of those deliver no colour or only
/// work together with another one.
fn lenses(m: &Manager) -> Vec<Lens> {
    let mut found: Vec<Lens> = vec![];
    // SAFETY: the list is only read before it is given back.
    unsafe {
        let mut list = null_mut();
        if ffi::ACameraManager_getCameraIdList(m.0, &mut list).0 != 0 || list.is_null() {
            return found;
        }
        for i in 0..(*list).numCameras.max(0) as usize {
            let id = CStr::from_ptr(*(*list).cameraIds.add(i)).to_owned();
            if let Some(l) = lens(m, id) {
                if !found.iter().any(|f| f.selfie == l.selfie) {
                    found.push(l);
                }
            }
        }
        ffi::ACameraManager_deleteCameraIdList(list);
    }
    found.sort_by_key(|l| l.selfie);
    found
}

fn lens(m: &Manager, id: CString) -> Option<Lens> {
    // SAFETY: entries point into `facts`, which outlives them.
    unsafe {
        let mut facts = null_mut();
        if ffi::ACameraManager_getCameraCharacteristics(m.0, id.as_ptr(), &mut facts).0 != 0 {
            return None;
        }
        let entry = |tag: ffi::acamera_metadata_tag| {
            let mut e = std::mem::zeroed::<ffi::ACameraMetadata_const_entry>();
            let got = ffi::ACameraMetadata_getConstEntry(facts, tag.0, &mut e).0 == 0 && e.count > 0;
            got.then_some(e)
        };
        let bytes = |t| entry(t).map(|e| std::slice::from_raw_parts(e.data.u8_, e.count as usize));
        let words = |t| entry(t).map(|e| std::slice::from_raw_parts(e.data.i32_, e.count as usize));

        use ffi::acamera_metadata_tag as tag;
        // Four numbers for each offer: format, width, height, and 1 for input streams.
        let sizes: Vec<_> = words(tag::ACAMERA_SCALER_AVAILABLE_STREAM_CONFIGURATIONS)
            .unwrap_or_default()
            .chunks_exact(4)
            .filter(|s| s[0] == ffi::AIMAGE_FORMATS::AIMAGE_FORMAT_YUV_420_888.0 as i32 && s[3] == 0)
            .map(|s| (s[1], s[2]))
            .collect();
        let made = best_size(&sizes).map(|size| Lens {
            size,
            // 0 is the front of the phone.
            selfie: bytes(tag::ACAMERA_LENS_FACING).is_some_and(|b| b[0] == 0),
            mounted: words(tag::ACAMERA_SENSOR_ORIENTATION).map_or(90, |w| w[0].rem_euclid(360) as u32),
            // 3 is continuous focus for video.
            refocuses: bytes(tag::ACAMERA_CONTROL_AF_AVAILABLE_MODES).is_some_and(|b| b.contains(&3)),
            id,
        });
        ffi::ACameraMetadata_free(facts);
        made
    }
}

/// What the camera's own threads tell ours.
struct Signals {
    picture: requests::SyncSender<()>,
    taken: AtomicBool,
}

unsafe extern "C" fn on_picture(s: *mut c_void, _: *mut ffi::AImageReader) {
    // One waiting message is enough: `next` always takes the newest picture.
    let _ = (*s.cast::<Signals>()).picture.try_send(());
}
unsafe extern "C" fn on_disconnected(s: *mut c_void, _: *mut ffi::ACameraDevice) {
    (*s.cast::<Signals>()).taken.store(true, Ordering::Relaxed);
}
unsafe extern "C" fn on_error(s: *mut c_void, _: *mut ffi::ACameraDevice, _: c_int) {
    (*s.cast::<Signals>()).taken.store(true, Ordering::Relaxed);
}
unsafe extern "C" fn on_session(_: *mut c_void, _: *mut ffi::ACameraCaptureSession) {}

/// A running camera. Dropped in one place, so opening may stop halfway.
struct Stream {
    reader: *mut ffi::AImageReader,
    device: *mut ffi::ACameraDevice,
    outputs: *mut ffi::ACaptureSessionOutputContainer,
    output: *mut ffi::ACaptureSessionOutput,
    target: *mut ffi::ACameraOutputTarget,
    request: *mut ffi::ACaptureRequest,
    session: *mut ffi::ACameraCaptureSession,
    /// The callbacks hold a pointer to this, so it must stay where it is and outlive them.
    signals: Box<Signals>,
    pictures: requests::Receiver<()>,
}

impl Stream {
    fn open(m: &Manager, lens: &Lens) -> Result<Self> {
        let (picture, pictures) = requests::sync_channel(1);
        let mut s = Self {
            reader: null_mut(),
            device: null_mut(),
            outputs: null_mut(),
            output: null_mut(),
            target: null_mut(),
            request: null_mut(),
            session: null_mut(),
            signals: Box::new(Signals { picture, taken: AtomicBool::new(false) }),
            pictures,
        };
        // SAFETY: every pointer comes from the call before it, and `Drop` gives all of them back in
        // the right order.
        unsafe {
            let context = (&raw const *s.signals).cast_mut().cast::<c_void>();
            let yuv = ffi::AIMAGE_FORMATS::AIMAGE_FORMAT_YUV_420_888.0 as i32;
            let made = ffi::AImageReader_new(lens.size.0, lens.size.1, yuv, HELD, &mut s.reader);
            if made.0 != 0 {
                return Err(trouble("image reader", made.0));
            }
            let mut listener =
                ffi::AImageReader_ImageListener { context, onImageAvailable: Some(on_picture) };
            ffi::AImageReader_setImageListener(s.reader, &mut listener);
            let mut window = null_mut();
            let got = ffi::AImageReader_getWindow(s.reader, &mut window);
            if got.0 != 0 {
                return Err(trouble("image window", got.0));
            }

            let mut callbacks = ffi::ACameraDevice_StateCallbacks {
                context,
                onDisconnected: Some(on_disconnected),
                onError: Some(on_error),
            };
            ok(
                ffi::ACameraManager_openCamera(m.0, lens.id.as_ptr(), &mut callbacks, &mut s.device),
                "open",
            )?;
            ok(ffi::ACaptureSessionOutputContainer_create(&mut s.outputs), "outputs")?;
            ok(ffi::ACaptureSessionOutput_create(window, &mut s.output), "output")?;
            ok(ffi::ACaptureSessionOutputContainer_add(s.outputs, s.output), "add output")?;
            let kind = ffi::ACameraDevice_request_template::TEMPLATE_PREVIEW;
            ok(ffi::ACameraDevice_createCaptureRequest(s.device, kind, &mut s.request), "request")?;
            ok(ffi::ACameraOutputTarget_create(window, &mut s.target), "target")?;
            ok(ffi::ACaptureRequest_addTarget(s.request, s.target), "add target")?;
            if lens.refocuses {
                let mode = ffi::acamera_metadata_tag::ACAMERA_CONTROL_AF_MODE.0;
                ffi::ACaptureRequest_setEntry_u8(s.request, mode, 1, &3);
            }
            let states = ffi::ACameraCaptureSession_stateCallbacks {
                context,
                onClosed: Some(on_session),
                onReady: Some(on_session),
                onActive: Some(on_session),
            };
            ok(
                ffi::ACameraDevice_createCaptureSession(s.device, s.outputs, &states, &mut s.session),
                "session",
            )?;
            ok(
                ffi::ACameraCaptureSession_setRepeatingRequest(
                    s.session,
                    null_mut(),
                    1,
                    &mut s.request,
                    null_mut(),
                ),
                "start",
            )?;
        }
        Ok(s)
    }

    fn picture(&self, size: (i32, i32), turn: u32) -> Result<Raw> {
        if self.pictures.recv_timeout(Duration::from_secs(1)).is_err() {
            return Err(trouble("no picture arrived", 0));
        }
        // SAFETY: the planes are only read while the image is held.
        unsafe {
            let mut image = null_mut();
            let got = ffi::AImageReader_acquireLatestImage(self.reader, &mut image);
            if got.0 != 0 || image.is_null() {
                return Err(trouble("picture", got.0));
            }
            let plane = |i: c_int| {
                let (mut data, mut len, mut stride, mut step) = (null_mut(), 0, 0, 0);
                let got = [
                    ffi::AImage_getPlaneData(image, i, &mut data, &mut len),
                    ffi::AImage_getPlaneRowStride(image, i, &mut stride),
                    ffi::AImage_getPlanePixelStride(image, i, &mut step),
                ];
                if got.iter().any(|g| g.0 != 0) || data.is_null() {
                    return Err(trouble("picture plane", got[0].0));
                }
                let data = std::slice::from_raw_parts(data.cast_const(), len.max(0) as usize);
                Ok(Plane { data, stride: stride as usize, step: step as usize })
            };
            let raw = (|| {
                let planes = [plane(0)?, plane(1)?, plane(2)?];
                upright(size.0 as u32, size.1 as u32, planes, turn, true)
            })();
            ffi::AImage_delete(image);
            raw
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: pointers that were never set are null and skipped. No callback runs after the
        // device and the reader are gone, so `signals` may go last.
        unsafe {
            if !self.session.is_null() {
                ffi::ACameraCaptureSession_stopRepeating(self.session);
                ffi::ACameraCaptureSession_close(self.session);
            }
            if !self.device.is_null() {
                ffi::ACameraDevice_close(self.device);
            }
            if !self.request.is_null() {
                ffi::ACaptureRequest_free(self.request);
            }
            if !self.target.is_null() {
                ffi::ACameraOutputTarget_free(self.target);
            }
            if !self.outputs.is_null() {
                ffi::ACaptureSessionOutputContainer_free(self.outputs);
            }
            if !self.output.is_null() {
                ffi::ACaptureSessionOutput_free(self.output);
            }
            if !self.reader.is_null() {
                let mut nobody = ffi::AImageReader_ImageListener { context: null_mut(), onImageAvailable: None };
                ffi::AImageReader_setImageListener(self.reader, &mut nobody);
                ffi::AImageReader_delete(self.reader);
            }
        }
    }
}

struct Phone {
    // Before `manager`, so that it is closed first.
    stream: Option<Stream>,
    lens: Lens,
    manager: Manager,
}

impl Source for Phone {
    fn next(&mut self) -> Result<Raw> {
        if self.stream.as_ref().is_some_and(|s| s.signals.taken.load(Ordering::Relaxed)) {
            self.stream = None;
        }
        let stream = match &mut self.stream {
            Some(s) => s,
            // Fails for as long as the app is in the background.
            none => none.insert(Stream::open(&self.manager, &self.lens)?),
        };
        let screen = penlight_mobile::screen_turn();
        let turn = if self.lens.selfie {
            self.lens.mounted + screen
        } else {
            self.lens.mounted + 360 - screen
        };
        stream.picture(self.lens.size, turn)
    }

    fn is_selfie(&self) -> bool {
        self.lens.selfie
    }

    fn is_away(&self) -> bool {
        self.stream.as_ref().is_none_or(|s| s.signals.taken.load(Ordering::Relaxed))
    }
}

fn name(l: &Lens) -> CameraInfo {
    let name = if l.selfie { "Front camera" } else { "Back camera" };
    CameraInfo { id: l.id.to_string_lossy().into_owned(), name: name.into() }
}

pub fn list() -> Vec<CameraInfo> {
    lenses(&Manager::new()).iter().map(name).collect()
}

pub fn open(id: Option<&str>) -> Result<Box<dyn Source>> {
    if !penlight_mobile::ask(Device::Camera) {
        return Err(Error::Denied(Device::Camera));
    }
    let manager = Manager::new();
    let mut found = lenses(&manager);
    if found.is_empty() {
        return Err(Error::Missing(Device::Camera));
    }
    let at = found.iter().position(|l| Some(l.id.to_string_lossy().as_ref()) == id).unwrap_or(0);
    let lens = found.swap_remove(at);
    let stream = Some(Stream::open(&manager, &lens)?);
    Ok(Box::new(Phone { stream, lens, manager }))
}
