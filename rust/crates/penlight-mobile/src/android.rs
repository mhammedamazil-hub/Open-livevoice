//! Android, through the Java classes every phone has. The app contains no Java code of its own.

use android_activity::{AndroidApp, WindowManagerFlags};
use jni::objects::{JObject, JObjectArray, JString, JValue};
use jni::refs::Global;
use jni::{jni_sig, jni_str, Env, JavaVM};
use penlight_core::Device;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

static APP: OnceLock<AndroidApp> = OnceLock::new();
/// Quarter turns of the screen, as `Display.getRotation` counts them.
static TURN: AtomicU32 = AtomicU32::new(0);
/// Left, top, right, bottom: what the status bar, the camera hole and the keyboard cover, in pixels.
static EDGES: [AtomicI32; 4] = [const { AtomicI32::new(0) }; 4];

/// To be called first, from `android_main`.
pub fn start(app: &AndroidApp) {
    let _ = APP.set(app.clone());
    look_around();
    // The event loop does not end when Android closes the activity, and Android waits for it. Ending
    // the process makes the next start a clean one.
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_millis(300));
        if yes(|env, activity| {
            env.call_method(activity, jni_str!("isDestroyed"), jni_sig!("()Z"), &[])?.z()
        }) {
            std::process::exit(0);
        }
    });
}

/// Where this app may keep files.
pub(crate) fn folder() -> Option<std::path::PathBuf> {
    APP.get()?.internal_data_path()
}

/// Runs `f` with the activity. Java exceptions end up in the log and as `None`.
pub(crate) fn java<T>(
    f: impl for<'l> FnOnce(&mut Env<'l>, &JObject<'_>) -> jni::errors::Result<T>,
) -> Option<T> {
    let app = APP.get()?;
    let done = JavaVM::singleton().ok()?.attach_current_thread(|env| -> jni::errors::Result<T> {
        let activity = app.activity_as_ptr() as jni::sys::jobject;
        // SAFETY: android-activity keeps this global reference for as long as `app` lives.
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&activity)? };
        f(env, &activity)
    });
    done.map_err(|e| log::warn!("java: {e}")).ok()
}

fn yes(f: impl for<'l> FnOnce(&mut Env<'l>, &JObject<'_>) -> jni::errors::Result<bool>) -> bool {
    java(f).unwrap_or(false)
}

/// Android allows most calls on views and system services only on the thread that draws.
fn on_main_thread(f: impl FnOnce() + Send + 'static) {
    if let Some(app) = APP.get() {
        app.run_on_java_main_thread(Box::new(f));
    }
}

fn permission(d: Device) -> Option<&'static str> {
    match d {
        Device::Camera => Some("android.permission.CAMERA"),
        Device::Microphone => Some("android.permission.RECORD_AUDIO"),
        Device::Speaker => None,
    }
}

pub fn allowed(d: Device) -> bool {
    let Some(name) = permission(d) else { return true };
    yes(|env, activity| {
        let name = env.new_string(name)?;
        let answer = env.call_method(
            activity,
            jni_str!("checkSelfPermission"),
            jni_sig!("(Ljava/lang/String;)I"),
            &[JValue::Object(name.as_ref())],
        )?;
        Ok(answer.i()? == 0)
    })
}

/// Asks the user if nobody has yet, and waits for the answer. Not for the thread that draws.
///
/// The answer arrives in a Java method this app does not have. So this watches for the permission to
/// appear, and takes it for a no when the question has left the screen without it.
pub fn ask(d: Device) -> bool {
    let Some(name) = permission(d) else { return true };
    if allowed(d) {
        return true;
    }
    on_main_thread(move || {
        java(|env, activity| {
            let name = env.new_string(name)?;
            let names = JObjectArray::<JString>::new(env, 1, &name)?;
            env.call_method(
                activity,
                jni_str!("requestPermissions"),
                jni_sig!("([Ljava/lang/String;I)V"),
                &[JValue::Object(names.as_ref()), JValue::Int(1)],
            )?
            .v()
        });
    });
    let (asked, mut seen, mut in_front) = (Instant::now(), false, 0);
    while asked.elapsed() < Duration::from_secs(120) {
        std::thread::sleep(Duration::from_millis(150));
        if allowed(d) {
            return true;
        }
        let focused = yes(|env, activity| {
            env.call_method(activity, jni_str!("hasWindowFocus"), jni_sig!("()Z"), &[])?.z()
        });
        if focused {
            in_front += 1;
            // Without a question on the screen, Android has refused on the user's behalf.
            if in_front > if seen { 4 } else { 14 } {
                return false;
            }
        } else {
            (seen, in_front) = (true, 0);
        }
    }
    false
}

/// Hands over the text on the clipboard, a moment later.
pub fn paste(done: impl FnOnce(String) + Send + 'static) {
    on_main_thread(move || {
        let text = java(|env, activity| {
            let name = env.new_string("clipboard")?;
            let board = env
                .call_method(
                    activity,
                    jni_str!("getSystemService"),
                    jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                    &[JValue::Object(name.as_ref())],
                )?
                .l()?;
            let clip = env
                .call_method(
                    &board,
                    jni_str!("getPrimaryClip"),
                    jni_sig!("()Landroid/content/ClipData;"),
                    &[],
                )?
                .l()?;
            if clip.is_null() {
                return Ok(None);
            }
            let item = env
                .call_method(
                    &clip,
                    jni_str!("getItemAt"),
                    jni_sig!("(I)Landroid/content/ClipData$Item;"),
                    &[JValue::Int(0)],
                )?
                .l()?;
            let text = env
                .call_method(
                    &item,
                    jni_str!("coerceToText"),
                    jni_sig!("(Landroid/content/Context;)Ljava/lang/CharSequence;"),
                    &[JValue::Object(activity)],
                )?
                .l()?;
            text_of(env, &text).map(Some)
        });
        if let Some(Some(t)) = text {
            done(t);
        }
    });
}

/// `toString` of any Java object.
pub(crate) fn text_of(env: &mut Env<'_>, o: &JObject<'_>) -> jni::errors::Result<String> {
    let s = env.call_method(o, jni_str!("toString"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
    let s = env.cast_local::<JString>(s)?;
    s.try_to_string(env)
}

/// Finds out how the screen is held and what covers its edges. The answers appear a moment later.
pub fn look_around() {
    on_main_thread(|| {
        java(|env, activity| {
            let windows = env
                .call_method(
                    activity,
                    jni_str!("getWindowManager"),
                    jni_sig!("()Landroid/view/WindowManager;"),
                    &[],
                )?
                .l()?;
            let display = env
                .call_method(
                    &windows,
                    jni_str!("getDefaultDisplay"),
                    jni_sig!("()Landroid/view/Display;"),
                    &[],
                )?
                .l()?;
            let turn = env.call_method(&display, jni_str!("getRotation"), jni_sig!("()I"), &[])?.i()?;
            TURN.store(turn.rem_euclid(4) as u32, Ordering::Relaxed);

            let edges = covered(env, activity)?;
            for (kept, now) in EDGES.iter().zip(edges) {
                kept.store(now, Ordering::Relaxed);
            }
            Ok(())
        });
    });
}

fn covered(env: &mut Env<'_>, activity: &JObject<'_>) -> jni::errors::Result<[i32; 4]> {
    let window =
        env.call_method(activity, jni_str!("getWindow"), jni_sig!("()Landroid/view/Window;"), &[])?.l()?;
    let view =
        env.call_method(&window, jni_str!("getDecorView"), jni_sig!("()Landroid/view/View;"), &[])?.l()?;
    let insets = env
        .call_method(
            &view,
            jni_str!("getRootWindowInsets"),
            jni_sig!("()Landroid/view/WindowInsets;"),
            &[],
        )?
        .l()?;
    if insets.is_null() {
        return Ok([0; 4]);
    }
    let sdk = env
        .get_static_field(jni_str!("android/os/Build$VERSION"), jni_str!("SDK_INT"), jni_sig!("I"))?
        .i()?;
    if sdk < 30 {
        let mut side = |name| env.call_method(&insets, name, jni_sig!("()I"), &[])?.i();
        return Ok([
            side(jni_str!("getSystemWindowInsetLeft"))?,
            side(jni_str!("getSystemWindowInsetTop"))?,
            side(jni_str!("getSystemWindowInsetRight"))?,
            side(jni_str!("getSystemWindowInsetBottom"))?,
        ]);
    }
    let kinds = jni_str!("android/view/WindowInsets$Type");
    let mut mask = 0;
    for kind in [jni_str!("systemBars"), jni_str!("displayCutout"), jni_str!("ime")] {
        mask |= env.call_static_method(kinds, kind, jni_sig!("()I"), &[])?.i()?;
    }
    let sides = env
        .call_method(
            &insets,
            jni_str!("getInsets"),
            jni_sig!("(I)Landroid/graphics/Insets;"),
            &[JValue::Int(mask)],
        )?
        .l()?;
    let mut side = |name| env.get_field(&sides, name, jni_sig!("I"))?.i();
    Ok([
        side(jni_str!("left"))?,
        side(jni_str!("top"))?,
        side(jni_str!("right"))?,
        side(jni_str!("bottom"))?,
    ])
}

/// How far the screen is turned from the way the phone was built, in degrees.
pub fn screen_turn() -> u32 {
    TURN.load(Ordering::Relaxed) * 90
}

/// Pixels covered on the left, at the top, on the right and at the bottom.
pub fn edges() -> [f32; 4] {
    std::array::from_fn(|i| EDGES[i].load(Ordering::Relaxed) as f32)
}

pub fn keep_awake(on: bool) {
    let Some(app) = APP.get() else { return };
    let (awake, none) = (WindowManagerFlags::KEEP_SCREEN_ON, WindowManagerFlags::empty());
    if on {
        app.set_window_flags(awake, none);
    } else {
        app.set_window_flags(none, awake);
    }
}

/// Back to the home screen, with the app still in memory.
pub fn leave() {
    on_main_thread(|| {
        java(|env, activity| {
            env.call_method(activity, jni_str!("moveTaskToBack"), jni_sig!("(Z)Z"), &[JValue::Bool(true)])?
                .z()
        });
    });
}
