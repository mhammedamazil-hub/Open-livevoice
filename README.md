# Penlight

**An independent, open-source-inspired clone of ChatGPT Live Voice, powered by Google's Gemini Live API.**

Talk to an AI that sees through your camera. Point it at something, ask out loud, and it answers with a
voice. It can also draw on the live picture, right on top of the real object.

> [!IMPORTANT]
> This is **not an official OpenAI product**. It is not made, endorsed or supported by OpenAI, and it does
> not use OpenAI's services. It is not a Google product either. "ChatGPT" and "Gemini" belong to their owners.

The app itself is called **Penlight**. Everything is written in Rust, and the same code runs on Linux,
Windows, macOS, Android, iPhone and iPad, and in the browser as WebAssembly.

![The first screen: a camera picture with one bright pool of light, and a barrel for the key](rust/docs/first-screen.jpg)

**[Download the latest release](https://github.com/mhammedamazil-hub/Penlight/releases/latest)**

## What it does

- **Live voice conversation.** Speak and listen in real time. Interrupt it by talking.
- **Live camera.** Gemini looks at one picture a second while the conversation is on.
- **Drawing on the picture.** Circles, arrows, numbered steps and turn directions, which follow the object
  when the camera moves. Off until you turn it on.
- **A second model for hard questions.** Maths and small print go to a stronger model together with a sharp
  photo. Off until you turn it on.
- **Subtitles**, mute, a choice of camera and voice, and automatic reconnecting.
- **Your own key.** It goes to Google and nowhere else. There is no server in between.

![Marks on a moving picture](rust/docs/live.jpg)

*This picture comes from the test bench: real footage and a scripted stand-in for Gemini.*

## State of version 0.0.2

This is an early release. Please read this before you rely on it.

- **It has run on one real Android phone** (version 0.0.1). The conversation worked, but answers stopped after a few words
  and marks landed beside the thing. Version 0.0.2 is made to fix both, but has not been tried on a phone or with the
  real Gemini yet.
- **The iPhone app has only run in Apple's simulator**, which has no camera.
  [What was tested, and how](rust/docs/TESTING.md) has the details.
- Nothing is signed by an identified developer, so systems will warn you. See [Install](#install).

## Compatibility

| System | File in the release | Needs |
|---|---|---|
| **Android** | `…-android.apk` | Android 8 or later. 64 and 32 bit ARM, x86-64 |
| **iPhone, iPad** | `…-ios-unsigned.ipa` | iOS 15 or later. You have to sign it yourself |
| **iOS simulator** | `…-ios-simulator.zip` | A Mac with Xcode |
| **Windows** | `…-windows-x86_64.zip`, `…-windows-aarch64.zip` | Windows 10 or 11, OpenGL 3 |
| **macOS** | `…-macos-universal.zip` | macOS 11 or later, Apple silicon or Intel |
| **Linux** | `…-linux-x86_64.tar.gz`, `…-linux-aarch64.tar.gz` | glibc 2.35 (Ubuntu 22.04, Debian 12 or newer), OpenGL 3, ALSA |
| **Browser** | `…-web-wasm.zip` | Chrome, Edge, Firefox, or Safari 16.4 or later. https or localhost |

How the systems differ: [rust/docs/PLATFORMS.md](rust/docs/PLATFORMS.md).

## Install

Take the file for your system from the
[releases](https://github.com/mhammedamazil-hub/Penlight/releases/latest). `SHA256SUMS.txt` has the checksums.

**Android.** Open the `.apk` on the phone and allow your browser or file manager to install apps. The app is
signed with a key made for that one build, so uninstall the old version before you install a new one.

**iPhone and iPad.** Apple allows no unsigned apps, so the `.ipa` has to be signed with your own Apple ID, for
example with [Sideloadly](https://sideloadly.io) or [AltStore](https://altstore.io). With a free Apple ID it has to
be renewed every seven days. Without that, use the browser version.

**Windows.** Unpack it and start `penlight.exe`. If SmartScreen stops it, choose *More info*, then *Run anyway*.

**macOS.** Unpack it and move `Penlight.app` to *Applications*. The first start is blocked. Allow it in
*System Settings → Privacy & Security → Open Anyway*.

**Linux.** Unpack it and start `./penlight`.

**Browser.** Unpack it and serve the folder. Cameras work only on https pages and on localhost:

```bash
python3 -m http.server -d penlight-0.0.2-web-wasm 8000    # then open http://localhost:8000
```

To put it on GitHub Pages, choose *GitHub Actions* as the source in the repository's *Settings → Pages*, then run the
*Website* workflow on the *Actions* page.

## The Gemini API key

1. Get a key at **<https://aistudio.google.com/app/apikey>**. There is a free tier.
2. Start the app and paste the key on the first screen.
3. Flip the switch.

There is no config file to edit. The key can be changed or removed in the app's settings, and it is kept here:

| | |
|---|---|
| Windows, macOS, Linux, iOS | The system's keychain. If there is none, the key is forgotten when you quit |
| Android | The app's private folder, encrypted with a key that stays in Android's keystore |
| Browser | Nowhere: forgotten when the tab closes. With *Remember key* it is in the browser's local storage |

For development, the desktop programs also read the environment variable `GEMINI_API_KEY`:

```bash
GEMINI_API_KEY="your-key" cargo run --release -p penlight-ui
```

**Never commit a key, and never build yours into a copy for others.** Anyone can read it out. On the free tier,
Google may use what you send to improve its products.

The models are `gemini-live-1` (or `gemini-4-live` if your key has no access to it), `gemini-3.5-flash-lite` for the
exact place of a mark, and `gemini-4-hydrogen` for hard questions. More in [rust/docs/GEMINI.md](rust/docs/GEMINI.md).

## Build it yourself

### Prerequisites

- [Rust](https://rustup.rs), the current stable version
- [Git](https://git-scm.com)
- On Debian or Ubuntu, these libraries:

```bash
sudo apt install pkg-config clang libclang-dev libasound2-dev libudev-dev libv4l-dev \
  libgl1-mesa-dev libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev \
  libx11-dev libxcursor-dev libxrandr-dev libxi-dev
```

### Run it on a computer

```bash
git clone https://github.com/mhammedamazil-hub/Penlight.git
cd Penlight/rust
cargo run --release -p penlight-ui
```

The program is then at `rust/target/release/penlight`.

All commands below are for the `rust/` folder.

### WebAssembly

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
web/build.sh
python3 -m http.server -d web/dist
```

If `wasm-opt` from [Binaryen](https://github.com/WebAssembly/binaryen) is installed, the result is smaller.

### Android

Needs the Android SDK (platform 35, build tools 35), NDK 27.2.12479018 and a Java JDK.

```bash
cargo install cargo-apk --version 0.10.0 --locked
export ANDROID_HOME=/path/to/sdk
export ANDROID_NDK_ROOT=$ANDROID_HOME/ndk/27.2.12479018
packaging/android.sh                       # target/packages/penlight-…-android.apk
```

### iPhone, iPad and Mac

Needs a Mac with Xcode 26. Xcode 27 does not work yet: see the note in `packaging/apple.sh`.

```bash
packaging/apple.sh ios                     # .ipa, to be signed by you
packaging/apple.sh ios-simulator
packaging/apple.sh macos                   # Penlight.app
```

### Tests

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

To try the app without a key, there is a [test bench](rust/docs/TESTING.md#try-it-yourself-without-a-key) that stands in for Gemini.

## What it is made of

| | |
|---|---|
| Language | Rust, edition 2021 |
| Screen | [egui](https://github.com/emilk/egui), drawn with OpenGL (Metal on iOS, WebGL 2 in browsers) |
| AI | Gemini Live API over WebSocket, `generateContent` over HTTPS |
| Sound | [cpal](https://github.com/RustAudio/cpal) and WebRTC's echo canceller in Rust, Web Audio in browsers |
| Camera | [nokhwa](https://github.com/l1npengtul/nokhwa) on computers, Camera2 on Android, AVFoundation on iOS, `getUserMedia` in browsers |
| Drawing on moving objects | An own tracker: pyramidal Lucas-Kanade and RANSAC |

## Repository

```
.github/workflows/     checks for every change, the release build, and the website
rust/                  the whole application
  Cargo.toml           the workspace
  crates/
    penlight-core      settings, conversation state, marks, geometry
    penlight-rt        runtime services that differ between native and browser
    penlight-vision    keeps marks attached to real objects
    penlight-gemini    the live session, its drawing tools, the second model
    penlight-audio     microphone, speaker, resampling, voice detection
    penlight-camera    pictures for the screen, the tracker and the AI
    penlight-mobile    what phones need: permissions, clipboard, key storage
    penlight-platform  keychain and settings
    penlight-app       the engine that joins all of this
    penlight-ui        the screen, and the program itself
  web/                 WebAssembly build
  packaging/           Android, iOS and macOS packages
  docs/                how it works, platforms, tests, Gemini
CHANGELOG.md  CONTRIBUTING.md  SECURITY.md
```

[How Penlight works](rust/docs/HOW-IT-WORKS.md) explains the inside.

## Troubleshooting

| Problem | What to do |
|---|---|
| "Google didn't accept that API key" | Copy the key again from [AI Studio](https://aistudio.google.com/app/apikey), and paste it again in Settings |
| "You've reached the free limit for now" | The free tier has limits. Yours are at <https://aistudio.google.com/rate-limit> |
| No picture in the browser | The page has to be on https or localhost, and the camera has to be allowed for it |
| "The camera is blocked" on a phone | Allow *Camera* and *Microphone* for Penlight in the phone's settings |
| No camera or microphone on a Mac | *System Settings → Privacy & Security → Camera* and *Microphone* |
| It does not notice that you interrupt it | Turn the volume down a little. At full volume a small loudspeaker distorts, and your voice cannot be told from its own |
| It stops in the middle of an answer | Update to 0.0.2 or later. If it still happens, use headphones, and please open an issue with the name of the phone |
| Marks land beside the thing | Hold the camera still while you ask, and say exactly which thing you mean. *Settings* must name a model for exact places |
| Android asks to scan the app, or says it might be harmful | See [below](#android-warns-about-the-app) |
| It ends when muted | Gemini hangs up after two minutes without sound or pictures |
| The key is not remembered on Linux | Install a keychain such as GNOME Keyring or KWallet |
| The build does not find ALSA, udev or clang | Install the libraries under [Prerequisites](#prerequisites) |
| `web/build.sh` asks for another wasm-bindgen | Its version has to match `Cargo.lock`. Install the one it names |
| More detail about an error | Start the desktop program with `RUST_LOG=debug` |

### Android warns about the app

Both warnings are about where the app comes from, not about something found in it.

- **"File might be harmful", from Chrome.** Chrome can say this about any `.apk` that does not come from a store. It says it
  less often if you have been on the page before that day and tap the link there yourself.
- **"App scan recommended", from Play Protect.** It has never seen this app before. *Scan app* sends it to Google and then
  installs it.

Nothing inside the app can switch these off. What does make them go away is a lasting signing key and a developer
account that Google has verified: [rust/docs/PLATFORMS.md](rust/docs/PLATFORMS.md#android-and-its-warnings).

## License

`rust/Cargo.toml` and the project's own notes declare the code as **MIT**. The original files came without a
license text and without the name of a copyright holder, so there is no `LICENSE` file yet. Until the owner adds one,
please ask before you build on this.

The typeface is Atkinson Hyperlegible Next by the Braille Institute, under the
[SIL Open Font License](rust/crates/penlight-ui/assets/notices/FONT-LICENSE.txt). Photo on the first screen: Alex Khoury, Pexels.
Footage in the second picture: cottonbro studio, Pexels.

The echo canceller is [sonora](https://github.com/dignifiedquire/sonora), a Rust version of the one in WebRTC, under the
[BSD 3-Clause License](rust/crates/penlight-ui/assets/notices/ECHO-CANCELLER-LICENSE.txt).
