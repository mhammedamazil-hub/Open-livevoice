//! The cameras of an iPhone or iPad, through AVFoundation.
//!
//! iOS delivers each picture on a queue of its own. That is where it is copied. `next` waits for the
//! copy, and iOS drops the pictures nobody is waiting for.

use super::*;
use crate::pixels::{upright, Plane};
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AnyThread, DefinedClass};
#[allow(deprecated)] // the replacement needs iOS 17
use objc2_av_foundation::AVCaptureVideoOrientation;
use objc2_av_foundation::{
    AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput, AVCaptureDevicePosition,
    AVCaptureDeviceTypeBuiltInWideAngleCamera, AVCaptureOutput, AVCaptureSession,
    AVCaptureSessionPreset1280x720, AVCaptureVideoDataOutput, AVCaptureVideoDataOutputSampleBufferDelegate,
    AVMediaTypeVideo,
};
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::{
    kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, CVPixelBuffer,
    CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString};

fn trouble(what: impl ToString) -> Error {
    Error::Hardware(Device::Camera, what.to_string())
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and this one does not implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "PenlightCameraEye"]
    #[ivars = requests::SyncSender<Result<Raw>>]
    struct Eye;

    unsafe impl NSObjectProtocol for Eye {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Eye {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn on_picture(&self, _: &AVCaptureOutput, sample: &CMSampleBuffer, _: &AVCaptureConnection) {
            // SAFETY: the buffer is valid while this method runs.
            if let Some(image) = unsafe { sample.image_buffer() } {
                let _ = self.ivars().try_send(copy(&image));
            }
        }
    }
);

impl Eye {
    fn new(pictures: requests::SyncSender<Result<Raw>>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(pictures);
        // SAFETY: NSObject's plain initialiser.
        unsafe { msg_send![super(this), init] }
    }
}

fn copy(image: &CVPixelBuffer) -> Result<Raw> {
    let (w, h) = (CVPixelBufferGetWidth(image), CVPixelBufferGetHeight(image));
    // SAFETY: the memory is only read between lock and unlock, and inside the size iOS reports.
    unsafe {
        if CVPixelBufferLockBaseAddress(image, CVPixelBufferLockFlags::ReadOnly) != 0 {
            return Err(trouble("locked picture"));
        }
        let plane = |i: usize, rows: usize| {
            let stride = CVPixelBufferGetBytesPerRowOfPlane(image, i);
            let data = CVPixelBufferGetBaseAddressOfPlane(image, i).cast::<u8>().cast_const();
            (!data.is_null()).then(|| (std::slice::from_raw_parts(data, stride * rows), stride))
        };
        let raw = match (plane(0, h), plane(1, h / 2)) {
            (Some((light, stride)), Some((colour, colour_stride))) if !colour.is_empty() => {
                let planes = [
                    Plane { data: light, stride, step: 1 },
                    Plane { data: colour, stride: colour_stride, step: 2 },
                    Plane { data: &colour[1..], stride: colour_stride, step: 2 },
                ];
                // iOS has already turned it.
                upright(w as u32, h as u32, planes, 0, false)
            }
            _ => Err(trouble("empty picture")),
        };
        CVPixelBufferUnlockBaseAddress(image, CVPixelBufferLockFlags::ReadOnly);
        raw
    }
}

struct Phone {
    session: Retained<AVCaptureSession>,
    output: Retained<AVCaptureVideoDataOutput>,
    /// The output does not keep these two alive.
    _eye: Retained<Eye>,
    _queue: DispatchRetained<DispatchQueue>,
    pictures: requests::Receiver<Result<Raw>>,
    selfie: bool,
    held: u32,
}

impl Phone {
    /// Tells iOS how the screen is held, so that pictures arrive upright.
    fn turn(&mut self) {
        let held = penlight_mobile::screen_turn();
        if held == self.held {
            return;
        }
        // SAFETY: the session belongs to this thread.
        #[allow(deprecated)] // as above
        unsafe {
            let Some(video) = AVMediaTypeVideo else { return };
            let Some(line) = self.output.connectionWithMediaType(video) else { return };
            if line.isVideoOrientationSupported() {
                line.setVideoOrientation(AVCaptureVideoOrientation(held as isize));
                self.held = held;
            }
        }
    }
}

impl Source for Phone {
    fn next(&mut self) -> Result<Raw> {
        self.turn();
        self.pictures
            .recv_timeout(Duration::from_secs(1))
            .unwrap_or_else(|_| Err(trouble("no picture arrived")))
    }

    fn is_selfie(&self) -> bool {
        self.selfie
    }

    fn is_away(&self) -> bool {
        // SAFETY: only reads a property.
        unsafe { self.session.isInterrupted() }
    }
}

impl Drop for Phone {
    fn drop(&mut self) {
        // SAFETY: the session belongs to this thread.
        unsafe {
            self.output.setSampleBufferDelegate_queue(None, None);
            self.session.stopRunning();
        }
    }
}

const SIDES: [(&str, &str, AVCaptureDevicePosition); 2] = [
    ("back", "Back camera", AVCaptureDevicePosition::Back),
    ("front", "Front camera", AVCaptureDevicePosition::Front),
];

fn device(side: AVCaptureDevicePosition) -> Option<Retained<AVCaptureDevice>> {
    // SAFETY: constants of the framework, and a method any thread may call.
    unsafe {
        AVCaptureDevice::defaultDeviceWithDeviceType_mediaType_position(
            AVCaptureDeviceTypeBuiltInWideAngleCamera,
            AVMediaTypeVideo,
            side,
        )
    }
}

pub fn list() -> Vec<CameraInfo> {
    let found = SIDES.iter().filter(|s| device(s.2).is_some());
    found.map(|(id, name, _)| CameraInfo { id: (*id).into(), name: (*name).into() }).collect()
}

pub fn open(id: Option<&str>) -> Result<Box<dyn Source>> {
    if !penlight_mobile::ask(Device::Camera) {
        return Err(Error::Denied(Device::Camera));
    }
    let wanted = SIDES.iter().filter(|s| Some(s.0) == id).chain(&SIDES);
    let (device, side) =
        wanted.filter_map(|s| Some((device(s.2)?, s.2))).next().ok_or(Error::Missing(Device::Camera))?;
    let (tx, pictures) = requests::sync_channel(1);
    let eye = Eye::new(tx);
    let queue = DispatchQueue::new("app.penlight.camera", None);
    // SAFETY: one thread sets the session up, uses it and lets go of it. The settings dictionary has
    // the key and the kind of value the framework asks for.
    let (session, output) = unsafe {
        let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device)
            .map_err(|e| trouble(e.localizedDescription()))?;
        let session = AVCaptureSession::new();
        let output = AVCaptureVideoDataOutput::new();
        let key: &NSString = &*(&raw const *kCVPixelBufferPixelFormatTypeKey).cast();
        let format = NSNumber::new_u32(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange);
        let format: &AnyObject = &format;
        output.setVideoSettings(Some(&NSDictionary::from_slices(&[key], &[format])));
        output.setAlwaysDiscardsLateVideoFrames(true);
        output.setSampleBufferDelegate_queue(Some(ProtocolObject::from_ref(&*eye)), Some(&queue));

        session.beginConfiguration();
        let fits = session.canAddInput(&input);
        if fits {
            session.addInput(&input);
        }
        let fits = fits && session.canAddOutput(&output);
        if fits {
            session.addOutput(&output);
        }
        if session.canSetSessionPreset(AVCaptureSessionPreset1280x720) {
            session.setSessionPreset(AVCaptureSessionPreset1280x720);
        }
        session.commitConfiguration();
        if !fits {
            return Err(trouble("the session refused the camera"));
        }
        (session, output)
    };
    let selfie = side == AVCaptureDevicePosition::Front;
    let mut phone = Phone { session, output, _eye: eye, _queue: queue, pictures, selfie, held: 0 };
    phone.turn();
    // SAFETY: as above. This waits until the camera runs, which is why it has a thread of its own.
    unsafe { phone.session.startRunning() };
    Ok(Box::new(phone))
}
