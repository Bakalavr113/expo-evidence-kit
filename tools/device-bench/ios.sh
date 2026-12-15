#!/usr/bin/env bash
# Build, install and auto-run the Rust/Hermes comparison on a physical iPhone.
#
#   DEVICE=<devicectl identifier> TEAM=<Apple development team ID> tools/device-bench/ios.sh
#
# Optional: SIZES="1000 10000 100000 250000", OUT=<results file>.
# Requires a prior `tools/build-mobile.sh ios`, the generated example/ios project and an
# Apple ID for TEAM added in Xcode. The team ID is passed to xcodebuild only; no project
# file is modified. Results are read from Documents/SQLite/bench-report.db in the app
# container because iOS Release builds can drop JS console output.
set -euo pipefail
: "${DEVICE:?set DEVICE (xcrun devicectl list devices)}"
: "${TEAM:?set TEAM to your Apple development team ID}"
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
IOS="$ROOT/packages/expo-evidence-kit/example/ios"
WORK=$(mktemp -d "${TMPDIR:-/tmp}/device-bench.XXXXXX")
OUT=${OUT:-$WORK/results.jsonl}
BUNDLE=dev.evidencekit.playground

fetch() { # Latest stored report for one size, if any.
  rm -f "$WORK"/bench.db*
  for f in bench-report.db bench-report.db-wal; do
    xcrun devicectl device copy from --device "$DEVICE" --domain-type appDataContainer \
      --domain-identifier "$BUNDLE" --source "Documents/SQLite/$f" \
      --destination "$WORK/${f/bench-report/bench}" > /dev/null 2>&1 || true
  done
  [ -f "$WORK/bench.db" ] && sqlite3 "$WORK/bench.db" \
    "SELECT json FROM report WHERE json LIKE '{\"count\":$1,%' ORDER BY at DESC LIMIT 1" 2>/dev/null || true
}

for size in ${SIZES:-1000 10000 100000 250000}; do
  echo "size $size: building" >&2
  (cd "$IOS" && EXPO_PUBLIC_BENCH_SIZE=$size xcodebuild -workspace EvidencePlayground.xcworkspace \
    -scheme EvidencePlayground -configuration Release -sdk iphoneos -derivedDataPath "$WORK/dd" \
    DEVELOPMENT_TEAM="$TEAM" CODE_SIGN_STYLE=Automatic -allowProvisioningUpdates build > "$WORK/build-$size.log" 2>&1)
  app=$(find "$WORK/dd/Build/Products/Release-iphoneos" -maxdepth 1 -name '*.app' | head -1)
  xcrun devicectl device install app --device "$DEVICE" "$app" > /dev/null
  before=$(fetch "$size")
  xcrun devicectl device process launch --device "$DEVICE" --terminate-existing "$BUNDLE" > /dev/null
  echo "size $size: running" >&2
  result=""
  for _ in $(seq 1 60); do
    sleep 15
    result=$(fetch "$size")
    if [ -n "$result" ] && [ "$result" != "$before" ]; then break; fi
    result=""
  done
  if [ -z "$result" ]; then echo "size $size: no result after 15 minutes" >&2; exit 1; fi
  echo "$result" | tee -a "$OUT"
done
echo "results: $OUT" >&2
