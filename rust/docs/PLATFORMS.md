# Platforms

| | State |
|---|---|
| **Browser, desktop** | Works. Run in Chromium with a simulated camera and microphone. |
| **Browser, phone** | The way to use Penlight on a phone, Android or iPhone. Uses the back camera and can switch to the front one. Checked at phone size, not on a real phone, and not in Safari. |
| **Linux** | Runs. The test machine had no webcam or sound card, so those parts are compiled but not exercised. |
| **Windows** | Compiles without warnings. Not run. |
| **macOS** | Never compiled so far. The CI workflow does that. |
| **Android app** | Compiles and links. Never run. No camera, see below. |
| **iPhone app** | Does not exist. Use the browser. |

The browser version needs https (or localhost), WebGL 2 and WebAssembly SIMD: Chrome, Edge and Firefox
from the last few years, Safari 16.4 or later. On a phone, *Add to Home Screen* gives it an icon and the
whole screen.

## Things that differ

* **Echo.** Browsers remove the speaker's sound from the microphone. The desktop programs do not, so use
  headphones there. Without them, Penlight only counts loud speech as an interruption while it is talking.
* **Other scripts.** Subtitles in Arabic, Chinese, Hindi and others use the system's fonts on the desktop.
  In the browser only Latin letters are included, so those subtitles are left out. The voice works in any
  language Gemini speaks.
* **In the background.** A hidden browser tab stops sending pictures. The voice goes on if the browser lets it.

## If you package it

* **macOS:** the app bundle's `Info.plist` needs `NSCameraUsageDescription` and
  `NSMicrophoneUsageDescription`, or the system blocks both without asking.
* **Windows:** nothing special.
* **Linux:** needs OpenGL 3, ALSA (PipeWire and PulseAudio provide it) and, to remember the key, a
  keychain such as GNOME Keyring or KWallet.

## What the Android app is missing

1. **A camera.** Implement `penlight_camera::Source` with the NDK's camera API. Everything after that
   already works: screen, tracker, uploads.
2. **Asking for permission.** The microphone permission is declared but not requested, so for now it has
   to be granted by hand in the system settings.
3. **Keeping the key.** It is forgotten when the app closes. `penlight_platform`'s `store` module is the place.
