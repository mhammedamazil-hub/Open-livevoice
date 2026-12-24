# Build it yourself

All commands are for the `rust/` folder of the repository.

## Prerequisites

- [Rust](https://rustup.rs), the current stable version
- [Git](https://git-scm.com)
- On Debian or Ubuntu, these libraries:

```bash
sudo apt install pkg-config clang libclang-dev libasound2-dev libudev-dev libv4l-dev \
  libgl1-mesa-dev libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev \
  libx11-dev libxcursor-dev libxrandr-dev libxi-dev
```

## Run it on a computer

```bash
git clone https://github.com/mhammedamazil-hub/Penlight.git
cd Penlight/rust
cargo run --release -p penlight-ui
```

The program is then at `target/release/penlight`.

The desktop programs also read the key from the environment variable `GEMINI_API_KEY`, which is handy while you work on
the code:

```bash
GEMINI_API_KEY="your-key" cargo run --release -p penlight-ui
```

## WebAssembly

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
web/build.sh
python3 -m http.server -d web/dist
```

If `wasm-opt` from [Binaryen](https://github.com/WebAssembly/binaryen) is installed, the result is smaller.

To put it on GitHub Pages, choose *GitHub Actions* as the source in the repository's *Settings → Pages*, then run the
*Website* workflow on the *Actions* page.

## Android

Needs the Android SDK (platform 35, build tools 35), NDK 27.2.12479018 and a Java JDK.

```bash
cargo install cargo-apk --version 0.10.0 --locked
export ANDROID_HOME=/path/to/sdk
export ANDROID_NDK_ROOT=$ANDROID_HOME/ndk/27.2.12479018
packaging/android.sh                       # target/packages/penlight-…-android.apk
```

## iPhone, iPad and Mac

Needs a Mac with Xcode 26. Xcode 27 does not work yet: see the note in `packaging/apple.sh`.

```bash
packaging/apple.sh ios                     # .ipa, to be signed by you
packaging/apple.sh ios-simulator
packaging/apple.sh macos                   # Penlight.app
```

## Tests

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

To try the app without a key, there is a [test bench](TESTING.md#try-it-yourself-without-a-key) that stands in for Gemini.
