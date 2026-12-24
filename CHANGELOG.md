# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org).

## [Unreleased]

### Changed

- Penlight has a license file now: it is under the [MIT License](https://github.com/mhammedamazil-hub/Penlight/blob/main/LICENSE). The file is part of the packages from the next release on.
- A new README. Build steps and troubleshooting moved to `rust/docs/`.

## [0.0.2] - 2026-12-23

### Fixed

- **Answers should no longer stop after a few words.** On a phone without headphones, the microphone heard Penlight's own
  voice, and Gemini took that for somebody interrupting it. The phone apps and the desktop programs now take their own voice out of
  what the microphone hears, and Gemini hears silence until somebody really talks over it.
- An answer is spoken to its end when the connection changes in the middle of it.
- Late sound no longer leaves gaps in the voice: a short reserve is built up first.
- What you said last no longer replaces the subtitle of the answer to it.

### Better

- **Marks land closer to where they belong.** A third model, `gemini-3.5-flash-lite`, looks for each thing in a sharp photo before its
  mark appears. Until now only the live model's rough guess was used, unless the second model was turned on. A mark
  appears up to two seconds later because of this.
- Marks stay on the picture they were meant for, also when Gemini draws late in a long answer.
- You can interrupt it over a loudspeaker on computers as well.

### Changed

- The project is called Penlight now, and so is its address on GitHub.

### Known limits

- This version has not been tried on a phone or with the real Gemini before its release. See
  [what was tested](rust/docs/TESTING.md).
- Close to full volume, Penlight often does not notice that you interrupt it.
- The Android app has another signature than 0.0.1. Uninstall the old one first, then enter the key again.

## [0.0.1] - 2026-12-23

The first public release.

### The app

- Live voice conversation with Gemini, with a live camera picture, subtitles and interruption by voice.
- Marks that Gemini draws on the picture, and that follow the object.
- A second model for hard questions, on request.
- Runs on Linux, Windows, macOS, and in the browser as WebAssembly.

### New in this repository

- Android: camera (back and front), questions for camera and microphone permission, clipboard, safe areas, the back
  gesture, and an encrypted place for the API key. The supplied version had none of these.
- iPhone and iPad: a native app, with camera, microphone and keychain. It did not exist before.
- Packages for every system, built by GitHub Actions.
- Everything is Rust. The separate TypeScript web page (Vite and React) of the supplied files is not part of the project any more.
- The version is 0.0.1. The supplied files said 0.2.0, but had never been released.

### Fixed

- `web/build.sh` can be started directly.
- The tests of the engine run on Windows, where a folder name contained a colon.
- A drawing asked for right after the first picture is no longer refused with "the camera is off".
- `RUST_LOG` also shows messages of the window and graphics libraries.

### Known limits

- No conversation with the real Gemini has been tested, because no API key was available.
- The phone apps have run in the Android emulator and the iPhone simulator, not on a real phone.
- No package is signed by an identified developer. The iOS app has to be signed before it can be installed.
- The desktop programs do not remove echo. Use headphones.

[0.0.2]: https://github.com/mhammedamazil-hub/Penlight/releases/tag/v0.0.2
[0.0.1]: https://github.com/mhammedamazil-hub/Penlight/releases/tag/v0.0.1
