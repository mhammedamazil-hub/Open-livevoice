#!/usr/bin/env bash
# Builds the Android app into target/packages/, for phones (64 and 32 bit), Chromebooks and emulators.
#
#   cargo install cargo-apk --locked
#   export ANDROID_HOME=…  ANDROID_NDK_ROOT=$ANDROID_HOME/ndk/27.2.12479018
#   packaging/android.sh
#
# Android installs an update only if it has the same signature as the installed app. To sign with a
# key of your own, set CARGO_APK_RELEASE_KEYSTORE and CARGO_APK_RELEASE_KEYSTORE_PASSWORD.
# Without them, this makes a key for this one build.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=$PWD/target/packages
mkdir -p "$out"
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android

if [ -z "${CARGO_APK_RELEASE_KEYSTORE:-}" ]; then
  echo "No key given: signing with a new one that is thrown away afterwards." >&2
  folder=$(mktemp -d)
  trap 'rm -rf "$folder"' EXIT
  export CARGO_APK_RELEASE_KEYSTORE=$folder/test.keystore
  export CARGO_APK_RELEASE_KEYSTORE_PASSWORD=penlight-test
  keytool -genkeypair -keystore "$CARGO_APK_RELEASE_KEYSTORE" -storepass "$CARGO_APK_RELEASE_KEYSTORE_PASSWORD" \
    -keypass "$CARGO_APK_RELEASE_KEYSTORE_PASSWORD" -alias penlight -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=Penlight test build"
fi

# Newer phones load memory in pages of 16 KB instead of 4.
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384"
cargo apk build --release -p penlight-ui --lib
cp target/release/apk/penlight-ui.apk "$out/penlight-$version-android.apk"
ls -lh "$out"
