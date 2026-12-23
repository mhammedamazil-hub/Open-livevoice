# What was tested, and what was not

23 December 2026, for version 0.0.2, on Linux and on GitHub's machines for Windows, macOS, Android and iOS. No webcam,
sound card or phone was available.

## A real phone, once

Version 0.0.1 ran on one real Android phone, with a real key. It installed, saw through the camera, heard, and answered.
Two things were wrong: answers stopped after a few words, and marks landed beside the thing.

**Version 0.0.2 is made to fix both, but has not been on a phone yet**, and has not talked to the real Gemini. What stands
behind the fixes:

* **Answers that stop.** The most likely reason: the app gave Gemini its own voice from the loudspeaker, and Gemini took
  it for an interruption. Tested with recorded speech in simulated rooms: 10 passages of 20 seconds, played at 8 settings from quiet to so loud
  that the loudspeaker distorts. The app never interrupted itself. Somebody who talked over it clearly got through
  every time at low and medium volume, about half of the time close to full volume, and never with a badly distorting
  loudspeaker. Quiet speech got through less often. The settings were chosen with these same recordings, and the
  simulation used the original echo canceller in C++. An automatic test does the same on a small scale with the one in the app.
* **Marks beside the thing.** Until now the live model's rough guess was used. Now a model made for looking at pictures
  finds the exact place first. The path is tested against a stand-in. How precise that model really is has not been measured.

## Not tested

* The iPhone app on a phone. The simulator has no camera, so the camera on iOS has never run.
* On any phone: Bluetooth headsets, phone calls in between, and battery use.

## Automatic: `cargo test --workspace`, 104 tests

GitHub runs them on Linux, Windows and macOS for every pull request, and those for sound and tracking also on an ARM
processor, as phones have.

| Part | What is checked |
|---|---|
| Whole engine | Against a scripted stand-in for Gemini, over a real WebSocket and real HTTP: sees, draws, has the exact place of a mark looked up, asks the second model a hard question, shows the note, subtitles, switches off. Also: falls back to Gemini 4 Live, explains a wrong key, refuses to draw while drawing is off. |
| Tracker | With an artificial camera whose movement is known exactly. While it moves, turns 20 degrees, zooms by a third and gets darker, a mark stays within 2 pixels of 180. An answer that comes 1.5 s late still lands on the object. A mark comes back after its object left the picture. Nothing jitters at rest. |
| Session | Resuming after a drop, finishing an answer before moving on when the server asks, refused handles, giving up, wrong keys |
| Messages | Everything sent and received, including untidy positions from the model |
| Sound | Resampling, voice detection, instant silence. In a simulated room with an echo, the app does not interrupt itself, and somebody who talks over it gets through |
| Camera | Webcam formats, a phone's picture turned upright, one upload a second, nothing sent before the start, unplugging, a camera the system has taken for a while, letting go of the device |
| Storage | The key never reaches the settings file, damaged files |
| Drawing | Rings, arrows and turn directions, mirrored pictures, the logo fits its box |

`cargo fmt` is clean, and so is `cargo clippy -D warnings` for Linux, Android, iOS and the browser.

## By hand

* **Version 0.0.2 in the Android 15 emulator, against a stand-in** that speaks two answers of 14 seconds and draws a mark
  in the wrong place: both answers were played to the end, with subtitles, the exact place was looked up within half a
  second, and the mark appeared there. The emulator has no loudspeaker, so this says nothing about echo.
* **Version 0.0.2 in the iOS 26 simulator**: starts, shows the first screen and keeps running.
* **Browser version in Chromium**, with a video file as the camera and a simulated microphone, against
  the stand-in: first screen, typing a key, camera, marks on moving footage, subtitles, note, settings.
* **Browser version against Google's real server** with a made-up key: the connection works, the key is
  refused, and the app says so.
* **Real handheld footage** of an engine being worked on: a ring drawn on one part stayed on it for the
  five seconds that were compared, with a hand moving in front of it.
* **Desktop version on Linux** with the same footage, wide and phone-sized windows.
* **First screen** at 360×640, 390×844, 820×1100, 1000×620, 1280×800 and 1920×1080.
* **Android 15 emulator**, with a made-up key, from the first start: typing the key with the keyboard open, both questions
  for permission, the picture of the back camera the right way up, Google refusing the key, a second start with
  the key from the encrypted store, the screen turned sideways, the back gesture, and the app still running after it.
* **iOS 26 simulator (iPhone 17)**, with a made-up key: typing the key with the keyboard open, both questions for permission,
  Google refusing the key, the screen turned sideways, and the app still running after it. The first try closed right at
  the start: the app asked for more than the graphics chip offers, which older iPhones (up to the 7) would not have had either.
* **macOS 26 and Linux**: the release builds start and show the first screen.

## Compiled only

Webcam and sound card access on every desktop system, the keychain, and the window on Windows. The tests do run there.

## With the real Gemini

Two more tests ask Google's servers about the example picture: whether an answer comes to its end, and how far a mark is
off. They need a key and are left out otherwise. **They have not been run yet.**

```bash
GEMINI_API_KEY=your-key cargo test -p penlight-gemini --test real -- --ignored --nocapture
```

They can also run on GitHub: store the key as the secret `GEMINI_API_KEY`, then start *CI* by hand on the *Actions* page.

## Try it yourself without a key

The test bench stands in for Gemini and plays a folder of JPEG pictures as the camera:

```bash
cargo run -p penlight-ui --example bench -- script.json folder-of-pictures/
```

The format of the script is described at the top of `crates/penlight-ui/examples/bench.rs`.
