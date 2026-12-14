# Progress · 14 December 2026

## Milestone 6 complete · E02

The standalone module and its example development client passed the multilingual native probe on iOS and Android emulators. Clean npm installs, TypeScript checks, lint and two wrapper tests passed. See the [build record](VALIDATION.md) and [module README](../packages/expo-evidence-kit/README.md).

## Milestone 5 complete · E01

The TypeScript comparison contract, reusable fixture runner and desktop SQLite reference passed strict checking and all three tests locally. The runner completed 13 steps with seven result assertions. See [decision 006](DECISIONS.md). Exact invoice extraction handles the multilingual fixture questions. Semantic retrieval remains untested by this runner.

## Milestone 4 complete · Hybrid ranking

Added external candidate fusion and hybrid vector scans with required document codes and per-channel rank explanations. See [decision 005](DECISIONS.md) and [Criterion results](VALIDATION.md). Keyword generation and code extraction remain host responsibilities.

## Milestone 3 complete · Evidence ranking (E03)

Baseline commit `2e62831` passed all 13 original tests. Added multi-chunk exact retrieval and pure candidate ranking against an active workspace snapshot. Results include validated original quotes, anchors, byte ranges, chunk IDs and revisions. See [decision 004](DECISIONS.md) and [benchmark](VALIDATION.md).

## Milestone 2 complete · In-memory exact top-K

Added workspace-specific stores, normalized document vectors, idempotent updates, conflict and stale revision errors, deletion tombstones and deterministic search. See [decision 003](DECISIONS.md) and [host comparison](VALIDATION.md). Ordered top-5 IDs matched Node at 1k, 10k and 100k vectors.

## Rust core foundation complete

Added the Cargo workspace, evidence-core vector module, typed errors, eight unit tests and Criterion benchmarks. [Decision 002](DECISIONS.md) covers borrowed f32 inputs, f64 arithmetic and zero handling. The SQL reference and research remain independent.

## Verified locally

- Apple Silicon macOS, rustc and Cargo 1.100.1, Node 22.13.0, Xcode 26.5, cargo-ndk 4.1.2. Android SDK lists NDK 23.1.7779620, 26.1.10909125, 27.0.12077973 and 27.1.12297006.
- Python probe passed. Workspace formatting and check, build, 22/22 tests (8 math, 5 store and 9 evidence) and all-target Clippy with warnings denied passed. All four [host benchmarks](VALIDATION.md) ran.
- From rust/ the following release library build passed.

```sh
cargo build --release --lib \
  --target aarch64-apple-ios --target aarch64-apple-ios-sim --target x86_64-apple-ios \
  --target aarch64-linux-android --target armv7-linux-androideabi --target x86_64-linux-android
```

## Limitations and next steps

Rust remains separate from the Expo clients. UniFFI, physical devices, release builds and remote authentication remain unverified. The host dot-product run had substantial outliers. CI now includes the TypeScript acceptance commands alongside Python. Remote CI execution remains unverified.

The mutable store still holds one vector per document. Multi-chunk snapshots require host-selected active revisions and borrowed original sections. There is no persistent index, epoch cancellation or semantic abstention threshold.

Next milestone — E04. Introduce evidence-ffi and pin UniFFI bindings and generator together. Expose asynchronous candidate ranking and compare native results with Rust fixtures.
