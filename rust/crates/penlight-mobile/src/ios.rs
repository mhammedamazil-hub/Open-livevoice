//! iPhone and iPad, through Apple's own frameworks.

use objc2::runtime::Bool;
use objc2::{msg_send, MainThreadMarker};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureDevice, AVMediaType, AVMediaTypeAudio, AVMediaTypeVideo,
};
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionCategoryOptions, AVAudioSessionCategoryPlayAndRecord,
    AVAudioSessionModeVideoChat,
};
use objc2_ui_kit::{UIApplication, UIPasteboard};
use penlight_core::Device;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::Duration;

/// `UIInterfaceOrientation`. 1 is upright.
static HELD: AtomicU32 = AtomicU32::new(1);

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

/// Finds out how the screen is held.
pub fn look_around() {
    let Some(main) = MainThreadMarker::new() else { return };
    let app = UIApplication::sharedApplication(main);
    // The replacement for this old method needs the scenes winit does not have yet.
    // SAFETY: takes nothing and returns an NSInteger.
    let held: isize = unsafe { msg_send![&*app, statusBarOrientation] };
    if (1..=4).contains(&held) {
        HELD.store(held as u32, Ordering::Relaxed);
    }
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
