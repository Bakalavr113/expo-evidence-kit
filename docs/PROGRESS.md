# Progress · 14 December 2026

## Milestone 2 complete · In-memory exact top-K

Added workspace-specific stores, normalized document vectors, idempotent updates, conflict and stale revision errors, deletion tombstones and deterministic search. See [decision 003](DECISIONS.md) and [host comparison](VALIDATION.md). Ordered top-5 IDs matched Node at 1k, 10k and 100k vectors.

## Rust core foundation complete

Added the Cargo workspace, evidence-core vector module, typed errors, eight unit tests and Criterion benchmarks. [Decision 002](DECISIONS.md) covers borrowed f32 inputs, f64 arithmetic and zero handling. The SQL reference and research remain independent.

## Verified locally

- Apple Silicon macOS, rustc and Cargo 1.100.1, Node 22.13.0, Xcode 26.5, cargo-ndk 4.1.2. Android SDK lists NDK 23.1.7779620, 26.1.10909125, 27.0.12077973 and 27.1.12297006.
- Python probe passed. Workspace formatting and check, build, 13/13 tests (8 math and 5 store) and all-target Clippy with warnings denied passed. All four [host benchmarks](VALIDATION.md) ran.
- From rust/ the following release library build passed.

```sh
cargo build --release --lib \
  --target aarch64-apple-ios --target aarch64-apple-ios-sim --target x86_64-apple-ios \
  --target aarch64-linux-android --target armv7-linux-androideabi --target x86_64-linux-android
```

## Limitations and next steps

Only Rust rlibs were compiled. Native linking, UniFFI, Expo, device tests and remote authentication remain unverified. The host dot-product run had substantial outliers. CI currently covers only the reference checks.

The store holds one vector per document and relies on a caller-supplied hash. Tombstones disappear on process exit. Multi-chunk anchors, durable storage and account-switch cancellation remain pending.

Next core step — implement E03 candidate ranking over an explicit active revision snapshot, deduplicate overlapping anchored hits and retain deterministic source references for future rank fusion. The demo track still needs E01 fixture execution and the adapter contract, then E02 Expo scaffolding.
