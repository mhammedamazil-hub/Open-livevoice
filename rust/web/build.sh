#!/usr/bin/env bash
# Builds Penlight for the browser into web/dist/. Any static host can serve that folder, but it
# has to be https: browsers only offer cameras to secure pages (and to localhost).
#
#   rustup target add wasm32-unknown-unknown
#   cargo install wasm-bindgen-cli --version <the version this script asks for>
#   web/build.sh && python3 -m http.server -d web/dist
set -euo pipefail
cd "$(dirname "$0")/.."

want=$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | tail -1 | cut -d'"' -f2)
have=$(wasm-bindgen --version 2>/dev/null | awk '{ print $2 }' || true)
if [ "$have" != "$want" ]; then
  echo "This needs wasm-bindgen $want (found: ${have:-none}):" >&2
  echo "  cargo install wasm-bindgen-cli --version $want --locked" >&2
  exit 1
fi

# SIMD keeps the tracker fast. Every browser since Safari 16.4 has it.
RUSTFLAGS="-C target-feature=+simd128" \
  cargo build --profile web --target wasm32-unknown-unknown -p penlight-ui --lib

out=web/dist
rm -rf "$out" && mkdir -p "$out"
wasm-bindgen --target web --no-typescript --omit-default-module-path \
  --out-dir "$out" target/wasm32-unknown-unknown/web/penlight_ui.wasm
if command -v wasm-opt >/dev/null; then
  wasm-opt -O2 --strip-debug --strip-producers --enable-simd --enable-bulk-memory --enable-nontrapping-float-to-int \
    --enable-sign-ext --enable-mutable-globals --enable-reference-types --enable-multivalue \
    "$out/penlight_ui_bg.wasm" -o "$out/small.wasm" && mv "$out/small.wasm" "$out/penlight_ui_bg.wasm"
fi
cp web/index.html web/manifest.webmanifest web/icons/* "$out"/
ls -lh "$out"
