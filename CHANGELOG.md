# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org).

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

[0.0.1]: https://github.com/mhammedamazil-hub/Open-livevoice/releases/tag/v0.0.1
