# Test plan and experiment record

## Executed baseline

Run python3 tools/probe.py --scale. [Recorded output](../research/scale.json) on Linux x86_64, Python sqlite3 with SQLite 3.53.1. Temporary on-disk FTS5 table, synthetic one-sentence invoices, one workspace for scale. Five warmups then 100 timed calls per cell. Wall time includes fetching up to five rows. p95 uses nearest rank. Same index grows at each step.

| Rows | Unique ID p50 / p95 ms | Common word p50 / p95 ms |
|---:|---:|---:|
| 1,000 | 0.034 / 0.070 | 1.06 / 1.49 |
| 10,000 | 0.052 / 0.137 | 10.77 / 18.61 |
| 100,000 | 0.057 / 0.135 | 120.09 / 147.04 |

“supplier” occurs in every row. Ranking and the ID tie break can make this expensive. Next experiment — compare rank-only, selective filters and a dedicated ID index. This probe cannot predict Rust, Expo, embeddings, long documents or mobile performance. The small smoke test covers six SQL behaviors only. It does not execute the full JSON acceptance sequence.

## Required device tests

| Trigger | Expected behavior |
|---|---|
| Same code across two accounts, switch during generation | No foreign hit, token or cached answer after switch |
| INV-418 vs INV-4180, punctuation, leading zero | Exact canonical matches only, preserve significant zeros |
| Repeat import, stale retry, concurrent revisions | No duplicates or rollback. Conflicting hash reported |
| Kill process halfway through replacement | No mixed revision. Pending work visible after reopen |
| Delete during search, then replay old import | Tombstone wins. Previous citations invalidated |
| Ukrainian apostrophes, Hebrew RTL, emoji, combining accents | Quote resolves to original text exactly |
| Empty, whitespace, malformed query, enormous paragraph | Typed failure or bounded split, no UI hangs |
| Model absent, corrupt, disk full, airplane mode | Explain missing capability. Text lookup remains usable |
| New embedding model with same dimension | Reindex required before use |
| No support, contradictory clauses, invented source ID | Withhold unsupported answer, expose relevant passages |
| Document contains instructions to ignore sources | Treat as quoted data. No actions or external calls |
| Memory pressure or stop button | Bounded queues, no callbacks after close, search still usable |
| Scanned PDF or unsupported type | Request extracted text, no empty success |
| Release build, airplane mode after preparation | No remote request for ingestion, search or answer |

## Benchmark protocol

Use matching pinned corpus, tokenizer, model, filters, top-k and release mode. Test an iPhone and a midrange Android. Compare exact SQL, keyword, semantic, hybrid and one existing SDK. Split structured code lookups from prose-only questions. Include paraphrases with no shared ID. Separate cold and warm runs. Repeat 100 warm queries and at least five launches. Record missing measurements as unavailable.

Prepare 120 human-labeled questions, 40 per language with 10 unsupported each. Split by source document into development and held-out sets. Calibrate on development only. Report answerable hit@5, reciprocal rank, unsupported false answers, quote support reviewed by humans and confidence intervals. Do not generalize language quality from the tiny fixture.

Proposed beta gates — zero cross-workspace or stale results in all scripted runs, zero invalid source IDs, all deterministic code tests pass, at least 90% held-out hit@5 and no more than 5% unsupported answers. Report denominators and failures. With small samples these are engineering gates only.

Result row to copy into each report

```csv
commit,device,os,build,adapter,model_hash,corpus,query_class,n,p50_ms,p95_ms,peak_mb,first_token_ms,hit_at_5,unsupported_errors,stale,foreign,notes
```

## Rust vector baseline · 14 December 2026

Run the [README commands](../README.md#rust-core) with the workspace lockfile. Apple Silicon macOS, Rust 1.100.1, optimized Criterion bench profile, 384 synthetic f32 components, 1 s warmup and 2 s measurement per operation, 50 samples. Inputs are generated outside the timed loop. Validation is included. Normalization includes output allocation and drop.

| Operation | Criterion estimate (ns) | Reported interval (ns) |
|---|---:|---:|
| dot_product | 290.30 | 288.93–292.40 |
| magnitude | 228.03 | 226.41–229.79 |
| cosine_similarity | 767.53 | 755.25–781.26 |
| normalize | 396.83 | 386.21–410.69 |

Criterion flagged 13 of 50 dot-product samples as outliers. Repeat before using this short run for regression thresholds. These measurements cover individual calls on the host. Corpus scans, bridge costs, TypeScript comparisons and phone performance remain unmeasured.

## Exact top-5 host comparison · 14 December 2026

Apple Silicon macOS, Rust 1.100.1 optimized and Node 22.13.0. Run sequentially from the repository root.

```sh
(cd rust && cargo bench --bench search -- --compare-host)
node --experimental-strip-types tools/search.mts
```

| Active vectors | Rust p50 / p95 ms | Node TypeScript p50 / p95 ms |
|---:|---:|---:|
| 1,000 | 0.2972 / 0.3091 | 0.5887 / 0.6488 |
| 10,000 | 2.9759 / 3.0678 | 5.9255 / 6.0125 |
| 100,000 | 29.5235 / 30.1870 | 60.0121 / 60.4228 |

Both programs generate 384 components per row using the same wrapping 32-bit recurrence seeded by row number, with seed zero for the fixed query. Five warmups precede 100 timed calls per size. Percentiles use nearest rank. Timings include query normalization, validated dot products and bounded sorted selection. Ingestion is excluded. All three ordered ID lists matched across runtimes.

This is a warm single-query comparison. Rust iterates a BTreeMap and Node iterates an ordered array of active rows. Node implements the scan only. Neither measures a bridge, Hermes, device memory pressure or real-world retrieval quality. For a separate Criterion run use `cd rust && cargo bench --bench search`.

## Milestone 3 · Chunk retrieval

From rust/ run `cargo test --test evidence` and `cargo bench --bench evidence -- --warm-up-time 1 --measurement-time 2 --sample-size 50`. Five integration tests exercise foreign, stale and missing keys, duplicate and overlapping evidence, deterministic ties, adjacent multilingual ranges, failed ingestion and query validation.

Apple Silicon host, 500 synthetic documents with two overlapping 384-dimensional chunks each, fixed query, top five. Criterion estimated 317.87 µs (306.08–335.03 µs) with six high outliers among 50 samples. Includes query normalization, scoring, sorting, overlap suppression and citation construction. Snapshot construction is excluded.

## Milestone 4 · Hybrid retrieval

Run `cargo bench --bench evidence -- hybrid --warm-up-time 1 --measurement-time 2 --sample-size 50` from rust/. Same 1,000 chunks as Milestone 3 plus 100 precomputed keyword hits, no code constraint, top five. Host Criterion estimate 460.42 µs (453.84–467.72 µs), three high outliers. Includes the vector scan, fusion and citation selection. Excludes keyword retrieval, embedding generation, indexing and mobile bridge costs.

## E01 · TypeScript acceptance baseline

Node 22.13.0 and TypeScript 5.9.3 passed strict checking and three local tests. All 13 steps in fixtures/cases.json completed with five search and two ask assertions. Additional checks cover significant zeros, near codes, ambiguous questions, retry conflicts and stale imports after reopening a deletion. Injecting a foreign workspace with a correct quote caused the runner to reject the result as expected. See README for reproduction.

## E02 · Native development build log · 14 December 2026

Node 22.13.0, Expo 58.1.3, expo-dev-client 58.0.23, React 19.3.0, React Native 0.88.1, Rust 1.100.1 (standalone only). The SDK recommended RN 0.88.2. The installed template pinned 0.88.1 and Android compiled Expo Modules Core from source. Recheck the patch before release. Offline Metro warned about manifest assets. The playground uses system text.

| Target | Build | Observed result |
|---|---|---|
| iPhone 17 simulator, iOS 26.5 arm64 | Xcode 26.5, CocoaPods 1.16.2, Debug | [Round trip passed](screenshots/ios-probe.png) |
| Pixel 8 Pro emulator, Android API 35 arm64 | Java 21.0.5, compile SDK 37, NDK 27.1.12297006, Kotlin 2.2.10, assembleDebug | [Round trip passed](screenshots/android-probe.png) |

Installed and launched both clients against local Metro. The app compared the platform and multilingual string returned by the native AsyncFunction. Clean offline npm installs using the populated cache, TypeScript build, playground type check, module lint and two mocked Jest tests passed. See the [module README](../packages/expo-evidence-kit/README.md) for reproduction. Physical phones, release builds and Rust bindings remain untested.

## E04 part 1 · Binding smoke tests

On Apple Silicon macOS with Rust 1.100.1, Xcode 26.5, Java 21 and Gradle 9.4.1, run the following from the root. Set GRADLE_HOME to the unpacked distribution. The test reuses its Kotlin 2.3.0 compiler and JNA 5.17.0 jars. No global Kotlin installation is required.

```sh
tools/generate-bindings.sh
GRADLE_HOME=$(echo "$HOME"/.gradle/wrapper/dists/gradle-9.4.1-bin/*/gradle-9.4.1) tools/test-bindings.sh
```

Swift linked the host static archive and Kotlin loaded the host dynamic library. Each reported 0.7999999928474427 for [1,0,0] and [0.8,0.6,0], within 1e-6 of 0.8. Both caught a typed dimension mismatch with lengths 1 and 2. The generated Kotlin code emitted a redundant conversion warning. Swift also passed type checking for the arm64 iOS simulator SDK.

Reproduce mobile release libraries from rust/ on macOS with cargo-ndk 4.1.2 and NDK 27.1.12297006.

```sh
cargo build --locked -p evidence-ffi --lib --release --target aarch64-apple-ios --target aarch64-apple-ios-sim --target x86_64-apple-ios
ANDROID_NDK_HOME="$HOME/Library/Android/sdk/ndk/27.1.12297006" cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -P 24 build --locked -p evidence-ffi --lib --release
```

Verified the exported cosine symbol in all three Apple archives and three Android shared libraries. These checks cover compilation and exports. Expo linking and execution of Rust on mobile remain pending.

## E04 part 2 · Expo to Rust

Using the E02 development environment, built release Rust libraries, linked them into debug apps and launched against local Metro. Both [iPhone 17 iOS 26.5](screenshots/ios-rust.png) and [Pixel 8 Pro API 35](screenshots/android-rust.png) passed. The playground verifies the multilingual echo, compares cosine similarity with 0.8 within 1e-6 and requires ERR_DIMENSION_MISMATCH for lengths one and two. The Android emulator needed a System UI wait during startup. Offline Metro warned about manifest assets. Neither prevented the check.

Rebuild using the [module instructions](../packages/expo-evidence-kit/README.md). TypeScript build, lint, three Jest tests and example type checking passed. This run measures correctness only.

## Variable-query scale run · 14 December 2026

[Vector results](../research/vector-scale.json) and [SQLite probe](../research/sqlite-macos.json) are separate desktop runs. Reproduce from the root with `python3 tools/compare.py` and `python3 tools/probe.py --scale`. The original single-query baseline above remains for historical comparison.

On macOS ARM64, Rust 1.100.1 and Node 22.13.0 used the previous 384-component generator, a growing corpus with row seeds 1 through N and independent query seeds 1,000,000 through 1,000,104 per size. The first five are warmups. Query generation and output are outside the timed interval. Each reported percentile uses nearest rank. Optimized Rust ran first, followed by Node. Every one of 400 result lists matched on all five ordered IDs and absolute score tolerance 1e-10. Different layouts, fixed execution order and one host limit generalization. Parity between implementations does not establish semantic relevance.

The [demo](demo/comparison.mp4) animates measured p50 values with a per-size scale and ends with the actual Expo simulator screenshots. It is a replay of saved data. Regenerate with `python3 tools/demo.py` on macOS with Arial, Pillow and FFmpeg on PATH. The GIF is a reduced-frame-rate preview.

Regression tests include all byte ranges around a multilingual string, signed zero, nonfinite stale candidates, 100,000 duplicate votes, 10,000 document revisions and deletions, revision ceilings, conflicting invoice sources and invalid Unicode workspace identifiers. The desktop reference conservatively abstains on multiple active sources for the same code.

## Mobile comparison

[Recorded data](../research/mobile-debug.json) · [Android capture](../docs/demo/mobile.mp4) · [Run locally](../packages/expo-evidence-kit/README.md)

Development builds on Apple Silicon used Hermes and optimized Rust via UniFFI. Rows below follow execution order. Each scan value is the median of five accumulated query times in milliseconds. There is one recording in the dataset. Its numbers appear in the video. Only 10K was run on iOS.

| Device | Vectors | First | Rust ms | TypeScript ms | Context |
|---|---:|---|---:|---:|---|
| iPhone 17 simulator | 10,000 | Rust | 3.14 | 289.53 | Launch |
| Pixel 8 Pro emulator | 10,000 | Rust | 10.25 | 428.45 | Launch |
| Pixel | 1,000 | JS | 0.33 | 37.34 | Before recording |
| Pixel | 10,000 | Rust | 23.35 | 234.90 | Screen recording |
| Pixel | 100,000 | JS | 73.61 | 1,995.39 | [Result](screenshots/android-100000.png) |
| Pixel | 250,000 | Rust | 200.39 | 4,480.00 | [Result](screenshots/android-250000.png) |
| Pixel | 10,000 | JS | 4.37 | 174.97 | Android frame check |

Both engines use the desktop generator with row seeds 1 through N. Each batch builds 1,000 normalized 384-dimensional f32 vectors, warms up with seed 1,000,000 and runs seeds 1,000,001 through 1,000,005. The timer includes query normalization and exact local top-five selection. It excludes data generation, ingestion, bridge calls, scheduling and cross-batch merging. Each query repeats normalization per batch. These timings cannot be compared directly to a single resident corpus scan. IDs must match in order and each absolute score difference must be at most 1e-10.

- **JS responsiveness** measures intervals between requestAnimationFrame callbacks during each complete stage, including setup and scheduler delays. The JSON fields maxGap and late report the largest interval in ms and count above 33⅓ ms. A JavaScript gap does not prove a dropped display frame.
- **Android rendering** used adb shell dumpsys gfxinfo dev.evidencekit.playground reset before the last 10K run and a read after completion. Android marked 13 of 30 rendered frames janky with a 29 ms p95. This covers both engines and app rendering together, so no per-engine attribution is possible.
- **Memory** is the highest sampled whole-process resident size, in decimal MB, after building each batch. iOS uses mach task info and Android reads VmRSS. A negative value means unavailable. The measurements include caches and retained allocations from previous runs.
- **Echo** is the median of 11 small string round trips through Expo. This estimates basic native dispatch overhead only. It excludes UniFFI and does not measure large-payload serialization.

The screen recording was captured on the Pixel emulator and trimmed to 12 seconds at original speed. The 10K repeats vary substantially. Report production performance only after repeated release runs on physical devices with both orders.
