# Penlight

Point your camera at something and ask about it out loud. Penlight sees it, answers with a voice,
and can draw on the live picture, right on top of the real object.

![The first screen](docs/first-screen.jpg)

Everything is written in Rust. The same code runs in a window on Windows, macOS and Linux, as an app on
Android, iPhone and iPad, and in any modern browser.

This is the application's own readme. [The one of the whole repository](../README.md) says how to install it.

## Start

You need one thing: a Gemini API key. It is free at <https://aistudio.google.com/apikey>.
Paste it on the first screen and flip the switch.

```bash
cargo run --release -p penlight-ui        # desktop
```

On Debian or Ubuntu, install these first:

```bash
sudo apt install pkg-config clang libclang-dev libasound2-dev libudev-dev libv4l-dev \
  libgl1-mesa-dev libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev \
  libx11-dev libxcursor-dev libxrandr-dev libxi-dev
```

For the browser version, see `web/build.sh`. For Android, iPhone, iPad and Mac packages, see `packaging/`.

## Using it

| | |
|---|---|
| **The switch** | Starts and ends the conversation. Before you flip it, nothing leaves your device. |
| **The pen** (or `D`) | Lets it draw: circles, arrows, numbered steps, which way to turn. Marks follow the object when you move the camera. |
| **The microphone** (or `M`) | Mutes you. The system's microphone light goes out. |
| **The dots** | Fill dark while it hears you and light up while it talks. |
| `Space` | Same as the switch. |

You can interrupt it at any time by talking.

When it draws, a small and quick model looks for the exact place of each thing first. That uses the same key too.

Two switches in Settings are off until you turn them on:

* **Draw on the picture.** Same as the pen.
* **Second model for hard questions.** Hands maths, small print and tricky problems to
  `gemini-4-hydrogen` together with a sharp photo. Its working appears as a note on the screen.
  It uses the same key.

![Marks on a moving picture](docs/live.jpg)

*The picture above comes from the test bench: real handheld footage and a scripted stand-in for Gemini.*

## Your key

* Windows, macOS, Linux, iPhone, iPad: kept in the system's keychain. If there is none, it is forgotten when you quit.
* Android: kept in the app's private folder, encrypted with a key that stays in Android's keystore.
* Browser: forgotten when you close the tab, unless you turn on "Remember key". Then it is in that
  browser's local storage, which other scripts on the same site could read.
* It is sent to Google and nowhere else, and never written to a log or to the settings file.

This works because everyone uses their own key. Never build your own key into a copy you give to
others: anyone can read it out. [docs/GEMINI.md](docs/GEMINI.md) explains what a shared version needs.

On the free tier, Google may use what you send to improve its products.

## Building with GitHub Actions

| Workflow | What you get |
|---|---|
| `ci.yml` | Formatting and lints for every system, and tests on Linux, Windows and macOS, for every pull request |
| `release.yml` | Packages for every system. For a tag like `v0.0.1` it also publishes them as a release. |

## Where things are

```
crates/
  penlight-core      types everyone shares: settings, conversation state, marks, geometry
  penlight-rt        the few runtime services that differ between desktop and browser
  penlight-vision    keeps marks attached to real objects while the camera moves
  penlight-gemini    the live session, its drawing tools, the second model
  penlight-audio     microphone, speaker, resampling, voice detection
  penlight-camera    pictures for the screen, the tracker and the AI
  penlight-mobile    what phones need: permissions, clipboard, key storage, screen edges
  penlight-platform  keychain and settings
  penlight-app       the engine that joins all of this
  penlight-ui        the screen, the logo, the ink
web/                 browser build
packaging/           Android, iPhone, iPad and Mac packages
docs/                how it works, what is tested, what is missing
```

## Credits

Typeface: Atkinson Hyperlegible Next, by the Braille Institute (SIL Open Font License, see
`crates/penlight-ui/assets/notices/`). Photo on the first screen: Alex Khoury, Pexels.
Footage in the second picture: cottonbro studio, Pexels. The echo canceller is WebRTC's, in the Rust version sonora
(BSD 3-Clause, same folder).

Code: MIT.
