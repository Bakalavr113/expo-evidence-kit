#!/usr/bin/env bash
# Build, install and auto-run the Rust/Hermes comparison on an Android device over adb.
#
#   tools/device-bench/android.sh            # uses the only connected device
#   ANDROID_SERIAL=<serial> tools/device-bench/android.sh
#
# Optional: SIZES="1000 10000 100000 250000", OUT=<results file>.
# Requires a prior `tools/build-mobile.sh android` and the generated example/android
# project. The Release APK uses the project's default signing. Reports are read from
# logcat (tag ReactNativeJS). Not yet verified on a physical Android device.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
ANDROID="$ROOT/packages/expo-evidence-kit/example/android"
WORK=$(mktemp -d "${TMPDIR:-/tmp}/device-bench.XXXXXX")
OUT=${OUT:-$WORK/results.jsonl}
PACKAGE=dev.evidencekit.playground
adb get-state > /dev/null

for size in ${SIZES:-1000 10000 100000 250000}; do
  echo "size $size: building" >&2
  (cd "$ANDROID" && EXPO_PUBLIC_BENCH_SIZE=$size ./gradlew --quiet assembleRelease > "$WORK/build-$size.log" 2>&1)
  adb install -r "$ANDROID/app/build/outputs/apk/release/app-release.apk" > /dev/null
  adb shell am force-stop "$PACKAGE"
  adb logcat -c
  adb shell monkey -p "$PACKAGE" -c android.intent.category.LAUNCHER 1 > /dev/null 2>&1
  echo "size $size: running" >&2
  result=""
  for _ in $(seq 1 180); do
    sleep 5
    result=$(adb logcat -d -s ReactNativeJS:I | grep -o "{\"count\":$size,.*" | tail -1 || true)
    [ -n "$result" ] && break
  done
  if [ -z "$result" ]; then echo "size $size: no result after 15 minutes" >&2; exit 1; fi
  echo "$result" | tee -a "$OUT"
done
echo "results: $OUT" >&2
