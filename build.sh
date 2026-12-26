#!/bin/bash
# Builds "dist/Notch Shelf.zip", a universal (Apple silicon + Intel) app.
# On a Mac this needs only Rust and Apple's command line tools. Elsewhere it
# needs ld64.lld and rcodesign (cargo install apple-codesign) on PATH, and
# ZIG_TBD, the path of lib/libc/darwin/libSystem.tbd from a Zig download.
set -euo pipefail
cd "$(dirname "$0")"
OUT="${CARGO_TARGET_DIR:-$PWD/target}"
export MACOSX_DEPLOYMENT_TARGET=12.0
if [ "$(uname)" != Darwin ]; then
  python3 cross/make-stubs.py "$OUT/stubs" "$ZIG_TBD" cross/symbols.txt
  export SDKROOT="$OUT/stubs"
  export RUSTFLAGS="-C linker=ld64.lld -C linker-flavor=ld64.lld -C link-arg=-syslibroot -C link-arg=$OUT/stubs -C link-arg=--error-limit=0"
fi
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-dead_strip_dylibs -C link-arg=-needed_framework -C link-arg=ServiceManagement"
[ "$(uname)" != Darwin ] || RUSTFLAGS="-C link-arg=-Wl,-needed_framework,ServiceManagement"
universal() { if [ "$(uname)" = Darwin ]; then lipo -create -output "$@"; else rcodesign macho-universal-create -o "$@"; fi; }
sign() { if [ "$(uname)" = Darwin ]; then codesign --force --sign - "$1"; else rcodesign sign "$1"; fi; }
CARGO_TARGET_DIR="$OUT/x86" cargo build --quiet --release --target x86_64-apple-darwin & x86=$!
CARGO_TARGET_DIR="$OUT/arm" cargo build --quiet --release --target aarch64-apple-darwin
wait $x86

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
rm -rf dist
app="dist/Notch Shelf.app/Contents"
mkdir -p "$app/MacOS" "$app/Resources"
universal "$app/MacOS/notch-shelf" \
  "$OUT/arm/aarch64-apple-darwin/release/notch-shelf" "$OUT/x86/x86_64-apple-darwin/release/notch-shelf"
chmod 755 "$app/MacOS/notch-shelf"
sed "s/@VERSION@/$version/" bundle/Info.plist > "$app/Info.plist"
cp bundle/AppIcon.icns "$app/Resources/"
printf 'APPL????' > "$app/PkgInfo"
sign "dist/Notch Shelf.app"
(cd dist && zip -qry "Notch Shelf.zip" "Notch Shelf.app")
ls -la "dist/Notch Shelf.zip"
