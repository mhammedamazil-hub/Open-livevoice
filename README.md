<p align="center">
  <img src="rust/crates/penlight-ui/assets/icon.svg" width="128" height="128" alt="Penlight icon: a white letter p on dark slate, its bowl drawn in one yellow sweep">
</p>

<h1 align="center">Penlight</h1>

<p align="center">
  <b>An independent, open-source-inspired clone of ChatGPT Live Voice, powered by Google's Gemini Live API.</b><br>
  Point your camera at something and ask out loud. Penlight sees it, answers with a voice,<br>
  and draws on the live picture, right on top of the real thing. Written entirely in Rust.
</p>

<p align="center">
  <img alt="100% Rust" src="https://img.shields.io/badge/100%25-Rust-b7410e?style=flat-square&logo=rust">
  <img alt="Android · iOS · Windows · macOS · Linux · Web" src="https://img.shields.io/badge/Android%20%C2%B7%20iOS%20%C2%B7%20Windows%20%C2%B7%20macOS%20%C2%B7%20Linux%20%C2%B7%20Web-one%20codebase-2f7bf5?style=flat-square">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-3a3a3a?style=flat-square"></a>
  <img alt="Status: early alpha" src="https://img.shields.io/badge/status-early%20alpha-d69e2e?style=flat-square">
  <br>
  <a href="https://github.com/mhammedamazil-hub/Penlight/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/mhammedamazil-hub/Penlight?style=flat-square&label=release&color=ffd033"></a>
  <a href="https://github.com/mhammedamazil-hub/Penlight/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/mhammedamazil-hub/Penlight/ci.yml?branch=main&style=flat-square&label=CI"></a>
</p>

<p align="center">
  <a href="https://github.com/mhammedamazil-hub/Penlight/releases/latest"><img alt="Download Penlight" src="https://img.shields.io/badge/Download%20Penlight-262E34?style=for-the-badge&logo=github&logoColor=ffd033" height="40"></a>
</p>

<p align="center">
  <a href="https://github.com/mhammedamazil-hub/Penlight/releases"><b>Releases</b></a> ·
  <a href="https://aistudio.google.com/app/apikey">Free Gemini API key</a> ·
  <a href="CHANGELOG.md">What's new</a>
</p>

<br>

<p align="center">
  <img src="rust/docs/images/hero.jpg" alt="Penlight looking at a desk: a coffee cup marked 1, Cup first; an open book marked 2, Then the book; a succulent marked 3, Plant last. The subtitle reads: Start with the cup, so nothing spills." width="100%">
  <br>
  <sub>"I want to clear this desk. Where do I start?" The answer is spoken, and the steps appear on the things themselves.</sub>
</p>

> [!NOTE]
> **Penlight runs on your own Gemini API key.** The [free tier](https://aistudio.google.com/app/apikey) is enough to start,
> and the key goes to Google and nowhere else. There is no Penlight account, and no server in between.

<p align="center">
  <a href="#features">Features</a> ·
  <a href="#everything-in-the-box">Everything in the box</a> ·
  <a href="#ink-that-stays-put">Ink that stays put</a> ·
  <a href="#your-key-your-data">Your key, your data</a> ·
  <a href="#under-the-hood">Under the hood</a> ·
  <a href="#get-started">Get started</a> ·
  <a href="#downloads">Downloads</a> ·
  <a href="#license-and-credits">License</a>
</p>

<br>

<table>
  <tr>
    <td width="25%" valign="top">
      <h3>🎙️ Talk, don't type</h3>
      A live conversation, out loud, in any language Gemini speaks. Cut in whenever you like, as you would with a person.
    </td>
    <td width="25%" valign="top">
      <h3>👁️ It sees what you see</h3>
      Your camera is part of the conversation. Ask "what is this?" and point, instead of describing it.
    </td>
    <td width="25%" valign="top">
      <h3>🖊️ It draws on the world</h3>
      Rings, arrows, numbered steps and turn directions land on the real object and stay on it while you move.
    </td>
    <td width="25%" valign="top">
      <h3>🦀 One app, everywhere</h3>
      One Rust codebase for phones, desktops and the browser. No Electron, no web view, no Java, no Swift.
    </td>
  </tr>
</table>

<br>

## Features

Every screenshot here is the real app. The scenes are examples, and the conversations are scripted.

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="rust/docs/images/draw.jpg" alt="A yellow ring around a blue pen on a desk, labelled Your pen. The subtitle reads: Right there, just below your cup." width="100%">
      <br>
      <sub>"Where did I put my pen?"</sub>
      <h3>It points, so you don't have to guess</h3>
      Some things are easier to show than to say. Penlight circles the part it means, shows which way to turn it, or numbers the steps.
      <br><br>
      Before a mark appears, a second, quick model looks for the exact place in a sharp photo. Press the pen button, or <kbd>D</kbd>, to let it draw.
    </td>
    <td width="50%" valign="top">
      <img src="rust/docs/images/think.jpg" alt="A notebook with the equation 3x + 5 = 20, circled and labelled x = 5. A note on the left shows the working: 3x = 15, x = 5, and a check" width="100%">
      <br>
      <sub>"Can you solve this one with me?"</sub>
      <h3>Hard questions get a closer look</h3>
      Maths, wiring and small print go to a stronger model, together with a sharp photo. Its working appears as a note on the screen while the voice explains it.
      <br><br>
      You can keep talking while it thinks. It is a switch in the settings, on the same key.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="rust/docs/images/talk.jpg" alt="Hands with a feeler gauge over an open engine. The subtitle reads: Which gap am I supposed to measure? The status says: Hearing you" width="100%">
      <br>
      <sub>Both hands busy, and still in the conversation.</sub>
      <h3>Hands-free, start to finish</h3>
      Flip one switch and talk. The row of dots fills dark while it hears you and lights up while it speaks, so you always know whose turn it is.
      <br><br>
      Subtitles run along, word by word. An echo canceller takes Penlight's own voice out of what the microphone hears.
    </td>
    <td width="50%" valign="top">
      <img src="rust/docs/images/phones.jpg" alt="Two phone screens: the first screen with the field for the Gemini API key, and a houseplant with one yellow leaf circled and labelled Cut this one" width="100%">
      <br>
      <sub>The first screen, and a houseplant with one leaf that has to go.</sub>
      <h3>Made for the phone in your hand</h3>
      Native apps for Android and iPhone, with the back camera, the front camera and large controls within reach of a thumb.
      <br><br>
      The same screen adapts to a tablet, a laptop with a webcam, and a browser tab.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="rust/docs/images/first-screen.jpg" alt="The first screen: a pipe with a valve in a pool of light, circled, with an arrow and the label Turn right to close. Below: Ask about anything your camera can see, and a field for the Gemini API key" width="100%">
      <br>
      <sub>The first screen. Paste the key, flip the switch.</sub>
      <h3>One key, and you're in</h3>
      No Penlight account, no config file. Paste a Gemini API key on the first screen and start talking. Phones and computers keep it in their own safe place, so you do this once.
    </td>
    <td width="50%" valign="top">
      <img src="rust/docs/images/settings.jpg" alt="The settings panel with switches for drawing, the second model and subtitles, and a choice of seven voices" width="100%">
      <br>
      <sub>The settings, over the live picture.</sub>
      <h3>Set it up your way</h3>
      Choose a voice, a camera, a microphone and a speaker. Turn drawing, the second model and subtitles on or off, also in the middle of a conversation.
    </td>
  </tr>
</table>

<br>

## Everything in the box

<table>
  <tr>
    <td width="33%" valign="top">
      <h4>🖊️ Eleven kinds of marks</h4>
      Circle · Box · Arrow · Line · Path · Turn right · Turn left · Check · Cross · Numbered step · Dot. In yellow, blue, red, green or white, with a short label beside them.
    </td>
    <td width="33%" valign="top">
      <h4>🎙️ A real conversation</h4>
      Interrupting, muting, live subtitles, six voices besides the default one, and automatic reconnecting that keeps the conversation going.
    </td>
    <td width="33%" valign="top">
      <h4>📷 Any camera</h4>
      Webcams, the front and back cameras of a phone, mirrored or not. Or turn the camera off and just talk.
    </td>
  </tr>
  <tr>
    <td width="33%" valign="top">
      <h4>🧠 Three models, one key</h4>
      <code>gemini-live-1</code> sees and talks, <code>gemini-3.5-flash-lite</code> finds the exact place to draw, and <code>gemini-4-hydrogen</code> takes the hard questions. You can change each of them in the settings.
    </td>
    <td width="33%" valign="top">
      <h4>⌨️ Everyday essentials</h4>
      <kbd>Space</kbd> starts and stops, <kbd>M</kbd> mutes, <kbd>D</kbd> lets it draw, <kbd>Esc</kbd> closes the note. Turning the microphone off really turns it off.
    </td>
    <td width="33%" valign="top">
      <h4>📦 Small and self-contained</h4>
      One program per desktop system, one <code>.apk</code> for every Android phone, one folder of static files for the web.
    </td>
  </tr>
</table>

<br>

## Ink that stays put

The model answers about a picture it saw a second or two ago, and your hand has moved since. Penlight has its own tracker for that.

- **It follows the object, not the screen:** about 140 corners are followed from picture to picture, so a mark moves, turns and zooms with the thing it belongs to.
- **It goes back in time:** every picture sent to Gemini is remembered together with its corners. A mark is placed in the picture the model was looking at, then carried to the present.
- **It finds its way back:** if the object leaves the view and returns, its mark returns with it.
- **It doesn't lag:** the picture on screen and its marks always belong to the same moment.

[How Penlight works](rust/docs/HOW-IT-WORKS.md) explains it step by step.

## Your key, your data

- **Nothing leaves the device before you flip the switch.** While a conversation is on, your voice and one picture a second go to Google.
- **Your key goes to Google and nowhere else.** It is never written to a log or to the settings file.
- **It is kept where your system keeps secrets:**

| System | Where the key is |
|---|---|
| Windows, macOS, Linux, iPhone, iPad | The system's keychain. If there is none, the key is forgotten when you quit |
| Android | The app's private folder, encrypted with a key that stays in Android's keystore |
| Browser | Nowhere: it is forgotten when the tab closes. With *Remember key*, in the browser's local storage |

On the free tier, Google may use what you send to improve its products. Never commit a key, and never build yours into a copy for others.

## Under the hood

- **Engine first:** one task owns all state, and the screen only sends commands and draws snapshots. Ten crates, each with one job.
- **Native on every system:** [egui](https://github.com/emilk/egui) on OpenGL, Metal on iPhone, WebGL 2 in the browser. Camera2, AVFoundation, webcams and `getUserMedia` for the picture, [cpal](https://github.com/RustAudio/cpal) and Web Audio for the sound.
- **No Java, no Swift:** the phone apps call the system's own classes directly from Rust.
- **Never behind:** queues are short and drop when full, so a slow network costs a picture, never memory.
- **Its own ears:** WebRTC's echo canceller, in its [Rust version](https://github.com/dignifiedquire/sonora), takes Penlight's voice out of what the microphone hears.
- **Tested:** more than 100 tests, from the tracker to whole conversations with a stand-in for Gemini.

## Get started

```sh
git clone https://github.com/mhammedamazil-hub/Penlight
cd Penlight/rust
cargo run --release -p penlight-ui     # the desktop app
cargo test --workspace                 # the tests
```

You need the current stable [Rust](https://rustup.rs). On Debian or Ubuntu, install these libraries first:

```sh
sudo apt install pkg-config clang libclang-dev libasound2-dev libudev-dev libv4l-dev \
  libgl1-mesa-dev libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev \
  libx11-dev libxcursor-dev libxrandr-dev libxi-dev
```

Then get a key at [aistudio.google.com](https://aistudio.google.com/app/apikey), paste it on the first screen and flip the switch.

[Build it yourself](rust/docs/BUILD.md) has the steps for Android, iPhone, Mac packages and WebAssembly. New contributors: start with [`CONTRIBUTING.md`](CONTRIBUTING.md).

> [!IMPORTANT]
> **Status:** Penlight is in early alpha. Expect rough edges, and please [file an issue](https://github.com/mhammedamazil-hub/Penlight/issues/new) when you hit one. Include your device, its system version, what you did and what happened, and leave your API key out of screenshots and logs.

## Documentation

| Page | What is in it |
|---|---|
| [How Penlight works](rust/docs/HOW-IT-WORKS.md) | The engine, the tracker, the echo canceller and the tools the model can call |
| [Build it yourself](rust/docs/BUILD.md) | Every platform, step by step |
| [Platforms](rust/docs/PLATFORMS.md) | What differs between systems, signing, and Android's warnings |
| [Gemini notes](rust/docs/GEMINI.md) | Models, limits, and what a shared version needs |
| [Testing](rust/docs/TESTING.md) | The tests, and how to try the app without a key |
| [Troubleshooting](rust/docs/TROUBLESHOOTING.md) | When something does not work |

## Security

How the key, the camera and the microphone are handled, and how to report a vulnerability, is in the [security policy](SECURITY.md).

## Downloads

The [latest release](https://github.com/mhammedamazil-hub/Penlight/releases/latest) has every file listed below. `<ver>` in the names is the version number, and `SHA256SUMS.txt` lists a checksum for every file.

### Android

| Build | File | Needs |
|---|---|---|
| Phones and tablets, ARM and x86-64 | `penlight-<ver>-android.apk` | Android 8 or later |

Open the file on the phone and allow your browser or file manager to install apps. Uninstall an older version first: each build has its own signature. If Android asks to scan the app, see [Android warns about the app](rust/docs/TROUBLESHOOTING.md#android-warns-about-the-app).

### iPhone and iPad

| Build | File | Needs |
|---|---|---|
| iPhone and iPad | `penlight-<ver>-ios-unsigned.ipa` | iOS 15 or later |
| Simulator | `penlight-<ver>-ios-simulator.zip` | A Mac with Xcode |

Apple allows no unsigned apps, so sign the `.ipa` with your own Apple ID, for example with [Sideloadly](https://sideloadly.io) or [AltStore](https://altstore.io). With a free Apple ID it has to be renewed every seven days.

### Windows

| Build | File | Needs |
|---|---|---|
| x64 (64-bit Intel/AMD) | `penlight-<ver>-windows-x86_64.zip` | Windows 10 or 11 |
| arm64 (Snapdragon and other ARM PCs) | `penlight-<ver>-windows-aarch64.zip` | Windows 10 or 11 |

Unpack it and start `penlight.exe`. If SmartScreen stops it, choose *More info*, then *Run anyway*.

### macOS

| Build | File | Needs |
|---|---|---|
| Universal (Apple silicon and Intel) | `penlight-<ver>-macos-universal.zip` | macOS 11 or later |

Unpack it and move `Penlight.app` to *Applications*. The first start is blocked: allow it in *System Settings → Privacy & Security → Open Anyway*.

### Linux

| Build | File | Needs |
|---|---|---|
| x86_64 | `penlight-<ver>-linux-x86_64.tar.gz` | glibc 2.35 or later (Ubuntu 22.04, Debian 12) |
| aarch64 (ARM64) | `penlight-<ver>-linux-aarch64.tar.gz` | glibc 2.35 or later |

Unpack it and start `./penlight`.

### Web (WebAssembly)

| Build | File | Needs |
|---|---|---|
| Static site | `penlight-<ver>-web-wasm.zip` | Chrome, Edge, Firefox, or Safari 16.4 or later |

Host the folder on any static server with https. On your own computer, `python3 -m http.server` in the folder and <http://localhost:8000> will do.

<br>

---

## License and credits

Penlight is licensed under the [MIT License](LICENSE).
Copyright (c) 2026 Amazil and the Penlight contributors.

Bundled parts keep their own open licenses. The typeface is Atkinson Hyperlegible Next by the Braille Institute, under the [SIL Open Font License](rust/crates/penlight-ui/assets/notices/FONT-LICENSE.txt). The echo canceller is [sonora](https://github.com/dignifiedquire/sonora), a Rust version of the one in WebRTC, under the [BSD 3-Clause License](rust/crates/penlight-ui/assets/notices/ECHO-CANCELLER-LICENSE.txt).

Photo of the valve: Alex Khoury, Pexels. Engine footage: cottonbro studio, Pexels. The desk, the notebook and the houseplant are generated pictures.

<sub>**Penlight is not an official OpenAI product, and not a Google product.** It is an independent project, not affiliated with, sponsored by or endorsed by OpenAI or Google, and it does not use OpenAI's services. "ChatGPT" is a trademark of OpenAI, and "Gemini" is a trademark of Google. These names are used only to describe what Penlight resembles and what it works with.</sub>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="rust/crates/penlight-ui/assets/logo-on-dark.svg">
    <img alt="Penlight" src="rust/crates/penlight-ui/assets/logo-on-light.svg" width="120">
  </picture><br>
  <sub>Made by <a href="https://github.com/mhammedamazil-hub">Amazil</a> and contributors.</sub>
</p>

## Star history

[![Star History Chart](https://api.star-history.com/svg?repos=mhammedamazil-hub/Penlight&type=Date&legend=top-left)](https://www.star-history.com/?repos=mhammedamazil-hub%2FPenlight&type=date&legend=top-left)
