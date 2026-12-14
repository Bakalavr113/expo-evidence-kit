#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
platform=${1:-all}
case "$platform" in ios|android|all) ;; *) echo "Use ios, android or all" >&2; exit 2 ;; esac
tools/generate-bindings.sh
module="$PWD/packages/expo-evidence-kit"
cd rust
export CARGO_TARGET_DIR="$PWD/target"
if [[ $platform != ios ]]; then
  dest="$module/android/generated"
  cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -P 24 -o "$dest/jniLibs" \
    build --locked --release -p evidence-ffi --lib
  mkdir -p "$dest/kotlin"
  cp target/bindings/expo/modules/evidencekit/rust/evidence_ffi.kt "$dest/kotlin/"
fi
if [[ $platform != android ]]; then
  cargo build --locked -p evidence-ffi --release --lib --target aarch64-apple-ios \
    --target aarch64-apple-ios-sim --target x86_64-apple-ios
  dest="$module/ios/Generated"
  mkdir -p "$dest"
  tmp=$(mktemp -d "$CARGO_TARGET_DIR/xc.XXXXXX")
  trap 'rm -rf "$tmp"' EXIT
  lipo -create target/{aarch64-apple-ios-sim,x86_64-apple-ios}/release/libevidence_ffi.a \
    -output "$tmp/libevidence_ffi.a"
  xcodebuild -create-xcframework \
    -library "$PWD/target/aarch64-apple-ios/release/libevidence_ffi.a" \
    -library "$tmp/libevidence_ffi.a" -output "$tmp/EvidenceCore.xcframework"
  ditto "$tmp/EvidenceCore.xcframework" "$dest/EvidenceCore.xcframework"
  cp target/bindings/{EvidenceKitCore.swift,EvidenceKitCoreFFI.h} "$dest/"
fi
