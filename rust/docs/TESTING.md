# What was tested, and what was not

23 December 2026, Linux, Rust 1.100. No API key, webcam, sound card or phone was available.

## Not tested: a conversation with the real Gemini

This is the big one. Without a key, nobody has yet heard Gemini answer through this app, or seen how
precisely it points when it draws. Everything around it is tested, up to and including Google's server
refusing a made-up key. If marks land beside the thing, turn on the second model: exact positions are its job.

## Automatic: `cargo test --workspace`, 82 tests

| Part | What is checked |
|---|---|
| Whole engine | Against a scripted stand-in for Gemini, over a real WebSocket and real HTTP: sees, draws, has the mark corrected by the second model, asks it a hard question, shows the note, subtitles, switches off. Also: falls back to Gemini 4 Live, explains a wrong key, refuses to draw while drawing is off. |
| Tracker | With an artificial camera whose movement is known exactly. While it moves, turns 20 degrees, zooms by a third and gets darker, a mark stays within 2 pixels of 180. An answer that comes 1.5 s late still lands on the object. A mark comes back after its object left the picture. Nothing jitters at rest. |
| Session | Resuming after a drop, moving on when the server asks, refused handles, giving up, wrong keys |
| Messages | Everything sent and received, including untidy positions from the model |
| Sound | Resampling, voice detection, not interrupting itself, instant silence |
| Camera | Webcam formats, one upload a second, nothing sent before the start, unplugging, letting go of the device |
| Storage | The key never reaches the settings file, damaged files |
| Drawing | Rings, arrows and turn directions, mirrored pictures, the logo fits its box |

`cargo fmt` and `cargo clippy -D warnings` are clean for Linux, Windows, Android and the browser.

## By hand

* **Browser version in Chromium**, with a video file as the camera and a simulated microphone, against
  the stand-in: first screen, typing a key, camera, marks on moving footage, subtitles, note, settings.
* **Browser version against Google's real server** with a made-up key: the connection works, the key is
  refused, and the app says so.
* **Real handheld footage** of an engine being worked on: a ring drawn on one part stayed on it for the
  five seconds that were compared, with a hand moving in front of it.
* **Desktop version on Linux** with the same footage, wide and phone-sized windows.
* **First screen** at 360×640, 390×844, 820×1100, 1000×620, 1280×800 and 1920×1080.

## Compiled only

Webcam and sound card access on every desktop system, the keychain, the whole of Windows and Android.
macOS was not even compiled.

## Try it yourself without a key

The test bench stands in for Gemini and plays a folder of JPEG pictures as the camera:

```bash
cargo run -p penlight-ui --example bench -- script.json folder-of-pictures/
```

The format of the script is described at the top of `crates/penlight-ui/examples/bench.rs`.
