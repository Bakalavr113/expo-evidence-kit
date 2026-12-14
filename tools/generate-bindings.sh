#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../rust"
case "$(uname -s)" in
  Darwin) ext=dylib ;;
  Linux) ext=so ;;
  *) echo 'Run on macOS or Linux' >&2; exit 1 ;;
esac
export CARGO_TARGET_DIR="$PWD/target"
cargo build --locked -p evidence-ffi --features bindgen --bin evidence-bindgen
cargo build --locked -p evidence-ffi --lib
target/debug/evidence-bindgen generate --library "target/debug/libevidence_ffi.$ext" \
  --config crates/evidence-ffi/uniffi.toml --no-format \
  --language swift --language kotlin --out-dir target/bindings
