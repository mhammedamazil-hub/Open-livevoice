//! iPhone and iPad, through Apple's own frameworks.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{msg_send, MainThreadMarker};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureDevice, AVMediaType, AVMediaTypeAudio, AVMediaTypeVideo,
};
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionCategoryOptions, AVAudioSessionCategoryPlayAndRecord,
    AVAudioSessionModeVideoChat,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSRect};
use objc2_ui_kit::{
    UIApplication, UIKeyboardFrameEndUserInfoKey, UIKeyboardWillChangeFrameNotification, UIPasteboard,
    UIScreen, UIWindow,
};
use penlight_core::Device;
use std::sync::atomic::{AtomicU32, Ordering};
use std::ptr::NonNull;
use std::sync::{mpsc, Once};
use std::time::Duration;

/// `UIInterfaceOrientation`. 1 is upright.
static HELD: AtomicU32 = AtomicU32::new(1);
/// Left, top, right, bottom: what the camera hole and the home bar cover, in points.
static EDGES: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
/// What the keyboard covers at the bottom, in points.
static KEYBOARD: AtomicU32 = AtomicU32::new(0);

fn medium(d: Device) -> Option<&'static AVMediaType> {
    // SAFETY: constants of the framework.
    unsafe {
        match d {
            Device::Camera => AVMediaTypeVideo,
            Device::Microphone => AVMediaTypeAudio,
            Device::Speaker => None,
        }
    }
}

pub fn allowed(d: Device) -> bool {
    let Some(m) = medium(d) else { return true };
    // SAFETY: may be called from any thread.
    unsafe { AVCaptureDevice::authorizationStatusForMediaType(m) == AVAuthorizationStatus::Authorized }
}

/// Asks the user if nobody has yet, and waits for the answer. Not for the thread that draws.
pub fn ask(d: Device) -> bool {
    let Some(m) = medium(d) else { return true };
    // SAFETY: may be called from any thread. The answer comes on a thread of the system's.
    unsafe {
        if AVCaptureDevice::authorizationStatusForMediaType(m) != AVAuthorizationStatus::NotDetermined {
            return allowed(d);
        }
        let (tx, rx) = mpsc::channel();
        let answer = block2::RcBlock::new(move |yes: Bool| {
            let _ = tx.send(yes.as_bool());
        });
        AVCaptureDevice::requestAccessForMediaType_completionHandler(m, &answer);
        rx.recv_timeout(Duration::from_secs(120)).unwrap_or(false)
    }
}

/// Hands over the text on the clipboard. iOS may ask the user first.
pub fn paste(done: impl FnOnce(String) + Send + 'static) {
    // SAFETY: called from the thread that draws, which is the main thread on iOS.
    if let Some(text) = unsafe { UIPasteboard::generalPasteboard().string() } {
        done(text.to_string());
    }
}

/// iOS puts the keyboard over the app and only tells those who ask.
fn follow_keyboard() {
    let moved = block2::RcBlock::new(|note: NonNull<NSNotification>| {
        // SAFETY: the notification is valid during this call, which is on the main thread. The entry
        // is an NSValue with a rectangle on the screen.
        unsafe {
            let (Some(main), Some(info)) = (MainThreadMarker::new(), note.as_ref().userInfo()) else {
                return;
            };
            let key: &AnyObject = UIKeyboardFrameEndUserInfoKey;
            let Some(value) = info.objectForKey(key) else { return };
            let keys: NSRect = msg_send![&*value, CGRectValue];
            #[allow(deprecated)] // the replacement needs scenes
            let screen = UIScreen::mainScreen(main).bounds();
            let covered = (screen.size.height - keys.origin.y).max(0.0);
            KEYBOARD.store(covered as u32, Ordering::Relaxed);
        }
    });
    // SAFETY: the block takes what this notification sends and holds nothing.
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(UIKeyboardWillChangeFrameNotification),
            None,
            None,
            &moved,
        )
    };
    // For as long as the app runs.
    std::mem::forget(observer);
}

/// Finds out how the screen is held and what covers its edges.
pub fn look_around() {
    let Some(main) = MainThreadMarker::new() else { return };
    static FOLLOWING: Once = Once::new();
    FOLLOWING.call_once(follow_keyboard);
    let app = UIApplication::sharedApplication(main);
    // The replacement for this old method needs the scenes winit does not have yet.
    // SAFETY: takes nothing and returns an NSInteger.
    let held: isize = unsafe { msg_send![&*app, statusBarOrientation] };
    if (1..=4).contains(&held) {
        HELD.store(held as u32, Ordering::Relaxed);
    }
    // SAFETY: as above, and returns a window or nothing.
    let window: Option<Retained<UIWindow>> = unsafe { msg_send![&*app, keyWindow] };
    if let Some(window) = window {
        let i = window.safeAreaInsets();
        for (kept, now) in EDGES.iter().zip([i.left, i.top, i.right, i.bottom]) {
            kept.store(now as u32, Ordering::Relaxed);
        }
    }
}

/// Points covered on the left, at the top, on the right and at the bottom.
pub fn edges() -> [f32; 4] {
    let mut edges = std::array::from_fn(|i| EDGES[i].load(Ordering::Relaxed) as f32);
    edges[3] = edges[3].max(KEYBOARD.load(Ordering::Relaxed) as f32);
    edges
}

/// `UIInterfaceOrientation`, which has the same numbers as `AVCaptureVideoOrientation`.
pub fn screen_turn() -> u32 {
    HELD.load(Ordering::Relaxed)
}

pub fn keep_awake(on: bool) {
    if let Some(main) = MainThreadMarker::new() {
        UIApplication::sharedApplication(main).setIdleTimerDisabled(on);
    }
}

/// Without this, iOS gives an app no microphone, and plays its sound through the earpiece.
pub fn prepare_sound() {
    let options = AVAudioSessionCategoryOptions::DefaultToSpeaker
        | AVAudioSessionCategoryOptions::AllowBluetoothHFP
        | AVAudioSessionCategoryOptions::AllowBluetoothA2DP;
    // SAFETY: the session may be used from any thread.
    unsafe {
        let session = AVAudioSession::sharedInstance();
        if let (Some(category), Some(mode)) =
            (AVAudioSessionCategoryPlayAndRecord, AVAudioSessionModeVideoChat)
        {
            let _ = session.setCategory_mode_options_error(category, mode, options);
        }
        let _ = session.setActive_error(true);
    }
}
