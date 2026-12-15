# Device comparison runs

Build the example in Release with `EXPO_PUBLIC_BENCH_SIZE`, install it, let it open the comparison by itself and collect the report. Each size is a separate build because the size is fixed at bundle time.

## iPhone

```sh
tools/build-mobile.sh ios
xcrun devicectl list devices            # copy the identifier
DEVICE=<identifier> TEAM=<team ID> tools/device-bench/ios.sh
```

- Add the Apple ID for `TEAM` in Xcode → Settings → Accounts once. Then trust the developer certificate on the phone (Settings → General → VPN & Device Management).
- Keep the phone **unlocked** and the app in the foreground. iOS refuses to launch apps on a locked device and the benchmark stops when the app goes to the background.
- The team ID is passed to `xcodebuild` only. Never commit signing settings or profiles.
- iOS Release builds can drop JS console output, so the app appends each report to `Documents/SQLite/bench-report.db`. The script copies that file from the app container.

## Android

```sh
tools/build-mobile.sh android
ANDROID_SERIAL=<serial> tools/device-bench/android.sh
```

The script reads the report from logcat. It has not yet been verified on a physical Android phone.

## Output

Each line is the JSON report shown on the comparison screen: median scan times, total stage time, longest JS frame gap, late frames and sampled RSS for Rust and Hermes. Copy results into `research/` and summarise them in `docs/VALIDATION.md`. A run is valid only if the app verified that all ordered top-five IDs and scores matched.
