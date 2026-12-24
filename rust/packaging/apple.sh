#!/usr/bin/env bash
# Builds Penlight for Apple systems into target/packages/. Needs a Mac with Xcode 26.
#
#   packaging/apple.sh macos           Penlight.app for Apple silicon and Intel
#   packaging/apple.sh ios             an .ipa for iPhone and iPad, NOT signed
#   packaging/apple.sh ios-simulator   Penlight.app for the simulator that comes with Xcode
#
# Use Xcode 26, not 27: apps built with the iOS 27 SDK have to use scenes, and the window library
# (winit 0.30) does not have them yet.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=$PWD/target/packages
icon=web/icons/icon-512.png
mkdir -p "$out"

build() {
  rustup target add "$1"
  cargo build --release --locked -p penlight-ui --bin penlight --target "$1"
}
plist() { # from, to, platform
  sed -e "s/@VERSION@/$version/" -e "s/@PLATFORM@/${3:-}/" "$1" > "$2"
  plutil -lint "$2"
}
shrink() { sips -z "$1" "$1" "$icon" --out "$2" > /dev/null; }

case "${1:-}" in
  macos)
    export MACOSX_DEPLOYMENT_TARGET=11.0
    build aarch64-apple-darwin
    build x86_64-apple-darwin
    app=$out/macos/Penlight.app
    rm -rf "$out/macos" && mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    lipo -create -output "$app/Contents/MacOS/penlight" target/{aarch64,x86_64}-apple-darwin/release/penlight
    plist packaging/macos/Info.plist "$app/Contents/Info.plist"
    icons=$out/macos/Penlight.iconset
    mkdir "$icons"
    for size in 16 32 128 256; do
      shrink $size "$icons/icon_${size}x$size.png"
      shrink $((size * 2)) "$icons/icon_${size}x$size@2x.png"
    done
    iconutil -c icns "$icons" -o "$app/Contents/Resources/Penlight.icns"
    rm -r "$icons"
    cp -r crates/penlight-ui/assets/notices "$app/Contents/Resources/"
    cp ../LICENSE "$app/Contents/Resources/notices/"
    # A signature without an identity. Apple silicon runs nothing without one.
    codesign --force --sign - "$app"
    codesign --verify --strict "$app"
    ditto -c -k --keepParent "$app" "$out/penlight-$version-macos-universal.zip"
    ;;
  ios | ios-simulator)
    export IPHONEOS_DEPLOYMENT_TARGET=15.0
    if [ "$1" = ios ]; then
      targets=(aarch64-apple-ios) platform=iPhoneOS app=$out/ios/Payload/Penlight.app
    else
      # For Macs with Apple silicon and with Intel.
      targets=(aarch64-apple-ios-sim x86_64-apple-ios) platform=iPhoneSimulator app=$out/ios-simulator/Penlight.app
    fi
    for target in "${targets[@]}"; do build "$target"; done
    rm -rf "${out:?}/$1" && mkdir -p "$app"
    lipo -create -output "$app/penlight" $(printf 'target/%s/release/penlight ' "${targets[@]}")
    plist packaging/ios/Info.plist "$app/Info.plist" $platform
    shrink 120 "$app/Icon60x60@2x.png"
    shrink 180 "$app/Icon60x60@3x.png"
    shrink 152 "$app/Icon76x76@2x~ipad.png"
    cp -r crates/penlight-ui/assets/notices "$app/"
    cp ../LICENSE "$app/notices/"
    if [ "$1" = ios ]; then
      (cd "$out/ios" && zip -qry "$out/penlight-$version-ios-unsigned.ipa" Payload)
    else
      codesign --force --sign - "$app"
      ditto -c -k --keepParent "$app" "$out/penlight-$version-ios-simulator.zip"
    fi
    ;;
  *)
    sed -n '2,6p' "$0" >&2
    exit 1
    ;;
esac
ls -lh "$out"
