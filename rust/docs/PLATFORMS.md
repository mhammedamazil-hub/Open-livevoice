# Platforms

[What was tested on each of them](TESTING.md) is a list of its own.

| | State |
|---|---|
| **Browser, desktop** | Works. Run in Chromium with a simulated camera and microphone. |
| **Browser, phone** | Uses the back camera and can switch to the front one. Checked at phone size, not on a real phone, and not in Safari. |
| **Linux** | Runs. The test machine had no webcam or sound card, so those parts are compiled but not exercised. |
| **Windows** | Builds, and all tests pass. The window itself has not been looked at. |
| **macOS** | Runs on macOS 26, and all tests pass. The test machine had no webcam or microphone. |
| **Android app** | Runs in the emulator: permissions, back camera, keyboard, stored key, turning the screen. Version 0.0.1 ran on one real phone. |
| **iPhone and iPad app** | Runs in the iPhone simulator: permissions, keyboard, turning the screen, the way to Gemini. The simulator has no camera. Not tried on a real iPhone. |

The browser version needs https (or localhost), WebGL 2 and WebAssembly SIMD: Chrome, Edge and Firefox
from the last few years, Safari 16.4 or later. On a phone, *Add to Home Screen* gives it an icon and the
whole screen.

## Things that differ

* **Echo.** Browsers remove the speaker's sound from the microphone. The programs and apps do it with an echo canceller of
  their own ([how](HOW-IT-WORKS.md#not-hearing-itself)). You can interrupt it by talking. If the volume is so high that the
  loudspeaker distorts, it may not notice you.
* **Other scripts.** Subtitles in Arabic, Chinese, Hindi and others use the system's fonts in the programs
  and apps. In the browser only Latin letters are included, so those subtitles are left out. The voice works
  in any language Gemini speaks.
* **In the background.** A hidden browser tab stops sending pictures. The voice goes on if the browser lets it.
  Android and iOS take the camera away from an app in the background. The picture returns with the app.
* **Drawing.** iPhones have only Metal, so the picture has a second painter there (`video_metal.rs`).
  Everywhere else it is OpenGL (`video.rs`). Both do the same.

## Android

* Android 8 (API 26) or later, with OpenGL ES 3. The app contains no Java code: it calls Android's own classes through JNI
  (`penlight-mobile/src/android.rs`) and the camera through the NDK (`penlight-camera/src/android.rs`).
* The key is encrypted with AES-GCM. The key for that never leaves Android's keystore. Uninstalling the app removes both.
* `packaging/android.sh` builds an `.apk` for ARM (64 and 32 bit) and x86-64. Google Play wants an `.aab` and a key of your
  own, which this does not make.

### Android and its warnings

Chrome may call the download harmful, and Play Protect may want to scan the app. Neither can be switched off from inside
the app. Both go by how well known the app and its developer are. What the owner of the project can do:

1. **Keep one signing key.** Without it, every build is a stranger again and cannot be installed over the old one. Make one,
   and store it in the repository's *Settings → Secrets and variables → Actions* as `ANDROID_KEYSTORE_BASE64` and
   `ANDROID_KEYSTORE_PASSWORD`. The release workflow then uses it.

   ```bash
   keytool -genkeypair -v -keystore penlight.keystore -alias penlight -keyalg RSA -keysize 4096 -validity 10000
   base64 -w0 penlight.keystore        # this is ANDROID_KEYSTORE_BASE64
   ```

2. **Register as an Android developer.** From January 2027, Google brings in step by step that phones install apps of
   unregistered developers only after a detour with a day's wait. A limited account is free, needs no identity document,
   and covers up to 50 phones. The full one costs 25 US dollars. Both need the lasting key.
3. **Ask Google to look at the app** with the
   [appeal form for Play Protect](https://developers.google.com/android/play-protect/warning-dev-guidance#request-appeal).
4. Or publish it in Google Play. That needs an `.aab`.

## iPhone and iPad

* iOS 15 or later. The camera goes through AVFoundation (`penlight-camera/src/ios.rs`).
* `packaging/apple.sh ios` makes an `.ipa` without a signature. A phone only installs it once it is signed with an Apple ID.
* **Build it with Xcode 26.** Apps built with the iOS 27 SDK have to use scenes, or iOS 27 closes them at the start. The
  window library (winit 0.30) has no scenes yet.

## If you package it yourself

* **macOS:** the app bundle's `Info.plist` needs `NSCameraUsageDescription` and
  `NSMicrophoneUsageDescription`, or the system blocks both without asking. `packaging/apple.sh macos` does that.
* **Windows:** nothing special.
* **Linux:** needs OpenGL 3, ALSA (PipeWire and PulseAudio provide it) and, to remember the key, a
  keychain such as GNOME Keyring or KWallet.
