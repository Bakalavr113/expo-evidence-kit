# Progress · 16 December 2026

## Exact code boundaries · 16 December 2026

The final review of `fix/review-t6` found that a dash still joined a suffix to a supported code and that №INV-418 was refused. Fixed with a table of 69 cases, each also checked inside a sentence, see decision 044. Formatting, 115 workspace tests, strict Clippy, the semantic example, 35 Jest tests, lint and typechecks passed. The apps were not rebuilt after this change.

## Review T6 follow-up · 16 December 2026

Merged refactor/remove-v1 at 3877613. Decision 042 supersedes 041. The schema 2 upgrade test still passes. Reproduced joined code false positives, prose false negatives, cache eviction masking inference errors, deferred WAL cleanup and three corrupt-vector backfill failures. A pinned reader left 107,152 bytes after a later write before the retry fix. After the fix that write emptied the log. Backfill retries outside bridge locks while the loader checks for damaged rows.

The JVM reload harness with a real Rust workspace lock returned BUSY before the bounded retry and passed afterward. The Android Release reload probe invoked reloadAppAsync during a synchronized write delayed by 800 ms. Expo delivered OnDestroy just after the call completed. The new JS instance read the committed row without BUSY. The timing instrumentation was removed.

On macOS arm64, 114 Rust tests passed, including the schema 2 upgrade. The separate tokenizer reference test, rustfmt, both Clippy configurations, the release semantic example, package build, lint, both TypeScript checks, 35 Jest tests and Swift and Kotlin binding smoke tests passed. Built all three Android and three Apple Rust targets.

Both platforms passed the code and gate probes on clean Release installs, with the reranker disabled for code and enabled for gate. Each gate returned 35 correct citations and 44 abstentions in 79 cases with zero wrong citations, false supports or leaks. Both Android builds ran R8. APK sizes were 26,077,777 and 59,542,115 bytes respectively. Median scoring was 119.6 ms on Android and 176.6 ms on iOS. The iOS pod host had a certificate mismatch. Used the SHA-512 verified Microsoft NuGet framework and matching v1.30.0 Objective-C sources locally, then restored the generated project. No physical devices tested. See [VALIDATION.md](VALIDATION.md) for paired cached load measurements on both virtual devices.

Follow-up for retrieval quality. On the shipped store, vector-only retrieval ranks the expected document first in 41/53 cases and hybrid in 38/53. Investigate the difference separately. No ranking changes in this review round.

## v1 import removed · 16 December 2026

Branch `refactor/remove-v1`, from `feature/t6-gate`, removes the import of the unreleased JSON format, see decision 042. 103 workspace tests, strict Clippy, the semantic example, 29 Jest tests, lint, typecheck and both binding smoke tests passed. Nine tests that covered only the import are gone. The native modules lost two functions, and the apps were not rebuilt.

## Review T6 · E3 and final checks

Listed retirement options in [MIGRATION-RETIREMENT.md](MIGRATION-RETIREMENT.md). No migration code removed. Decision 042 subsequently resolved this question.

On macOS arm64, formatting, 119 workspace tests, both Clippy invocations, the release semantic example and the separate tokenizer reference test passed. Both binding smoke tests and JVM cache and teardown tests passed. Built all six Rust targets, the arm64 iOS simulator module with reranking disabled, and the Android arm64 R8 Release example with reranking disabled (26,094,517 bytes, no ONNX entries). No physical device testing.

Final enabled Android R8 probe passed all 79 cases on fresh synthetic app data with zero false supports and leaks. Repeating against already seeded workspaces returned STALE. See VALIDATION.md. A future probe could isolate fixture workspaces per run.

## Review T6 · E2

The root export test failed before extraction. Updated the playground and examples to use expo-evidence-kit/diagnostics. The package build, both typechecks, lint and all 36 Jest tests passed.

## Review T6 · E1

Moved semantic CI and invoice examples to evidence-store. Six ported regression tests initially failed on whitespace, duplicate coordinates and overlapping results. Store tests now pass. The invoice example returns v2 p2 bytes 12..58 and abstains for INV-4180. See VALIDATION.md for the change in hybrid ranking.

## Review T6 · D

The pre-change reservation regression failed at 201.3 MB. After exact reservation it passed at 153.6 MB, falling to 15.36 MB after pruning 90%. The post-edit scope cost remains by decision 038. See VALIDATION.md for timings and the successful Android R8 gate probe.

## Review T6 · C

The new reason, configuration change and rollback tests failed before implementation. Store and FFI tests, 35 Jest tests, both typechecks and both binding smoke tests passed. The [mobile chunk proposal](MOBILE-CHUNKS.md) remains design only. Next measure tile capacity and scope rebuilds.

## Review T6 · B

Reproduced duplicate opens, missing cache pruning/eviction and missing web support in Jest. Extracted the synchronous teardown into a JVM regression test, where a held monitor blocked destroy. The asynchronous version passed, as did 34 Jest tests and the package typecheck. The device probe requires an explicitly regenerated Metro bundle when toggling its environment flag.

## Review T6 · A

On fix/review-t6 from 0a4f67a, macOS arm64. Reproduced suffix and mixed-code matches, blocked repair, repeated-term reweighting, config injection and a post-commit Busy with a pinned reader. The store suite and 18 search Jest tests passed after correction. Native lifecycle checks follow.

## T6 · Answerability gate · 16 December 2026

On `feature/t6-gate`, `verify` applies the stored gate to issued candidates, keyword `search` returns unverified candidates, and an optional reranker runs on iOS and Android. Only an exact code or an accepted gate is `supported`. See decisions 033 and 034. Both gate acceptance tests passed with only their ignore attributes removed.

The whole fixture ran with the real model on an iPhone 14 Pro, an iOS simulator and an Android emulator: 35 correct citations, no wrong citation, no false support and no leak on each. Scoring takes 112 ms per question on the phone. Loading the model adds about 545 MB of memory, and the runtime adds about 11 to 13 MB to a compressed app. See the [measurements](VALIDATION.md#t6-answerability-gate).

Formatting, 112 workspace tests, strict Clippy, the semantic example, 30 Jest tests, lint, typechecks, both binding smoke tests and six mobile Rust targets passed. One further test needs the 34 MB tokenizer and was run by hand.

Open points: memory on smaller phones, R8, a real embedding model on the device, and the broken certificate of the ONNX Runtime pod server. Next is T7 with a physical Android phone.

## T5 review fixes · 16 December 2026

A review found false refusals of ordinary text such as ПДВ-20, tie order that depended on insertion, slow eligibility checks, and differences between iOS and Android. All are fixed on `feature/t5-hybrid`, see decision 032 and the [measurements](VALIDATION.md#t5-hybrid-candidates). Fused queries at 100,000 chunks fell from 233 to 46 ms for a common term and from 123 to 6.5 ms for a rare one.

Formatting, 102 workspace tests with the two T6 tests ignored, strict Clippy, the semantic example, 27 Jest tests, lint, typechecks, both binding smoke tests, six mobile Rust targets and both Release examples passed. The desktop acceptance suite does not use this code and was not repeated.

Next is T6. Memory and speed on physical phones remain T7.

## T5 · Hybrid candidates · 16 December 2026

On `feature/t5-hybrid`, Rust loads packed vectors on a worker and updates them after commits. Expo exposes dated backfill and opt-in hybrid search. All 79 semantic cases reached the verification boundary with eligible citations. The two T6 gate tests remain ignored.

macOS arm64, Rust 1.100.1, iOS 26.5 simulator. Formatting, 97 passing locked workspace tests, strict all-feature Clippy, semantic example (41/53 Hit@1, zero leaks or ineligible citations), Expo lint, 26 Jest tests, package and example typechecks, Swift and Kotlin host binding smoke tests, six Rust mobile targets, Kotlin debug compilation and the Swift simulator module build passed. See [measurements](VALIDATION.md#t5-hybrid-candidates) and decisions 030–031.

A paused loader test covers repeated-write vector fill, replacement, pruning, backfill, compaction, live/reopen parity and query ID invalidation. The app queue test confirms keyword and exact calls finish while a vector query retries. Next implement T6 score verification for current IDs. Profile the eligibility SQL and RSS on physical devices before changing the scan. Native wrappers were compiled and the JS boundary was mocked. A full mobile app inference run remains outstanding.

## Store hardening · 16 December 2026

A review of T1–T4 found that an undated correction cancelled scheduled changes, replaced revisions affected ranking and speed, and words with ʼ or vowel signs matched incorrectly. Branch `fix/store-hardening` fixes these, adds `compact` and archive deletion, and removes `rankEvidence` and `lookupInvoice`. See decisions 028 and 029 and the [measurements](VALIDATION.md#store-hardening).

Formatting, workspace tests, strict Clippy, the semantic example, 24 Jest tests, typechecks, 16 acceptance tests on Node 26.8.2, both binding smoke tests and all six mobile Rust targets passed.

Next is T5. Open points: `missing_vectors` ignores scheduled revisions (added to the T5 brief), the database is not encrypted, and physical devices remain T7.

## T3 · Typed UniFFI boundary · 15 December 2026

Branched from local `feature/t4-code-patterns`. Generated Swift and Kotlin bindings with UniFFI 0.29.4. Expo async methods own one typed workspace per module. The JS queue keeps its cancellation and account-switch behavior. Single writes delegate to atomic batches. Keyword and exact queries apply dates before selecting citations. See decision 027.

On macOS arm64, formatting, both workspace test runs (77 passed, two later tests ignored), strict Clippy including locked all-features and the release semantic example passed. Hybrid Hit@1 was 41/53 with zero workspace leaks or ineligible citations. The Expo build, lint, 23 Jest tests, package and example typechecks, desktop typecheck and 16 acceptance tests passed. Both binding smoke tests and six mobile Rust targets passed. The two Release examples completed their native fixtures and [100k E05 probes](VALIDATION.md#t3-typed-batches). Cumulative writes took 9.069 s on Android and 8.500 s on iOS. Cold opens were slower than T2 on both devices.

Next is T5 hybrid retrieval and compaction. The verification interface forwards the existing store error until T6. Repeat measurements on physical devices in T7.

## T4 · Configurable exact codes · 15 December 2026

Started from T2 at 94bd835. The store owns literal matching and explicit pattern changes. The Expo API accepts a pattern at open and preserves invoice defaults. The separate SQLite comparison accepts a pattern per open. The example adds Purchasing without changing existing workspaces. Decision 026 records migration trade-offs.

The T4 contract passed unchanged before removing its ignore. The former core invoice boundary cases now run against the configured store. On macOS arm64 with Rust 1.100.1, formatting, workspace tests (75 passed, two gate tests ignored), locked tests, strict Clippy and the release semantic example passed. The example retained hybrid Hit@1 of 41/53 with zero leaks and zero ineligible citations. The Expo package build, lint, 20 Jest tests, example typecheck and all 16 desktop acceptance tests with Node 26.8.2 passed. All six Rust mobile targets built. [Release example checks](VALIDATION.md#t4-configurable-codes) passed on both virtual devices.

Next is T3. The brief now calls for a typed JS batch of up to 100 changes in one transaction and a repeat of the 100k E05 write probe. Physical devices remain T7.

## T2 · Native SQLite migration · 15 December 2026

Branched from T1 at 7ff7c57. Separate commits corrected the SIGKILL child and implemented atomic vector backfill. T2 moved native JSON requests to evidence-store, removed the memory cap and made the demo call native search directly. The migration archives originals and reports omitted codes. New databases use the same staged creation path. Existing model-free workspaces can enable embeddings once. See decisions 024 and 025.

Both original migration tests passed with ignores still present. Only their ignore attributes were removed. Regression coverage includes archive recovery, lock ownership, invalid batches, model upgrades, metadata lookup plans and mixed-case demo input. The public Rust backfill call borrows a slice of updates, like a read-only TypeScript array. Returning an error before commit drops the transaction and rolls back its writes.

On macOS 26.6.2 arm64 with Rust 1.100.1, workspace tests passed with 69 tests and three later tasks ignored. Formatting, strict Clippy, locked tests and the release semantic example passed. Hybrid Hit@1 stayed 41/53 with zero workspace leaks or ineligible citations. The Expo build, lint, 18 Jest tests and example typecheck passed. Release Rust builds covered three iOS and three Android targets. The first Xcode build exhausted free space. Retrying with the existing DerivedData cache after clearing rebuildable artifacts succeeded.

Both virtual devices reached 100,000 rows. See [E05 and read benchmarks](VALIDATION.md#t2-sqlite-workspace--15-december-2026).

Next is migration review before merge, followed by T4. T4 specifies an explicit pattern migration. T5 now includes date-aware compaction. Until then revision history grows. The example's separate E05 adapter data is outside the v1 JSON migration. Physical device validation remains T7.

## T1 · SQLite store and exact codes · 15 December 2026

Implemented the standalone v2 store on feature/t1-store. The four T1 acceptance tests passed before and after removing only their ignore attributes. Four additional tests cover contention and configuration, eligibility counts and required codes, validation and FTS triggers, and recovery after killing a confirmed writer. See decision 023 and the [Criterion results](VALIDATION.md#t1-sqlite-store).

On macOS 26.6.2 arm64 with Rust 1.100.1, formatting, workspace tests (57 passed, five later tasks ignored), strict Clippy and the locked release semantic example passed. The core example retained hybrid Hit@1 of 41/53 with zero workspace leaks and zero ineligible citations. Cargo checked evidence-store on arm64 iOS, arm64 and x86_64 iOS simulators, and arm64, armv7 and x86_64 Android. These are compile checks only.

Next is T2 migration, FFI integration and the mobile storage probe. App size, device durability and the iOS system SQLite comparison remain unmeasured. Keyword and vector retrieval and verification remain future tasks.

## Prepared for implementation · 15 December 2026

The semantic fixture now covers effective dates: a payment revision and a deletion that take effect in 2027. With 79 queries, vector retrieval found 41 of 53 answerable questions first, every effective-date case included, with no leak and no early or superseded citation (decision 022). Both reranker gates kept zero false support on the held-out split: bge-reranker-v2-m3 answered 23 of 26 and mmBERT-small 20 of 26. Their scores are recorded in fixtures/semantic-scores.json.

`evidence-store` now exists as a test-first skeleton of the R12/R17 design, with ignored acceptance tests for the contract, revisions, codes, effective dates, migration, crash durability and gate replay. [CODEX-TASKS.md](CODEX-TASKS.md) has seven briefs. CI runs the semantic example on recorded vectors. Device runs moved to tools/device-bench. The iOS script built and installed but could not launch on the locked phone; its earlier version completed all four sizes.

## First physical phone · 15 December 2026

The Release playground ran on an iPhone 14 Pro with iOS 27.2.1. All four sizes matched every ordered top-five result. Rust scanned 250,000 vectors in 14 ms against 1.75 s in Hermes and kept the JS thread free of long frames. See [the comparison](VALIDATION.md#physical-iphone-comparison--15-december-2026). E04 ranking parity still needs the full native ranking API, and Android still needs a physical device.

## Semantic acceptance and answerability · 15 December 2026

The [semantic fixture](VALIDATION.md#semantic-acceptance--15-december-2026) now has 73 queries, including hard negatives and a calibration/test split. Vector retrieval with multilingual-e5-small found the right source first for 37 of 48 answerable questions; keyword search found 4. No mode leaked a workspace or cited a stale revision. Raw cosine could not detect unanswerable questions. The [answerability study](VALIDATION.md#answerability-gate--15-december-2026) found two gates with zero false support or wrong citations on the held-out questions: bge-reranker-v2-m3 (21 of 24, about 571 MB) and the mmBERT-based multilingual-reranker-small (20 of 24, about 268 MB). See decision 021. Next: measure reranker cost on phones, then implement R12 and R17 from the design.

## sqlite-vec comparison · 15 December 2026

[Exact vector search](VALIDATION.md#exact-vector-search-with-sqlite-vec--15-december-2026) with sqlite-vec 0.1.9 matched all 400 Rust top-five lists. Median latency at 250,000 vectors was 10.8 ms in Rust, 73.1 ms in sqlite-vec and 123.6 ms in Node on the host. This supports keeping Rust for vector scoring and fusion (R17) while SQLite owns storage (R12). Phones, quantized columns and memory remain unmeasured.

## E06 · Host comparison · 15 December 2026

[Results, methods and reproduction](E06.md). The published react-native-rag 0.11.0 memory store retained account data with application caching. Rebuilding it from SQLite passed all seven assertions, as did E05 alone. Fresh stores lost prior data at step four. Host measurements cover 30 combinations of engine, size and query with 50 measured calls each. Node 26.8.2, SQLite 3.53.4, arm64 macOS and release Rust. Verified two benchmark runs, 47 workspace tests, formatting and Clippy. No physical phone, native OP-SQLite plugin or semantic model in this comparison.

Next local deliverable is E07 deletion and resume with the offline demo. Complete E04 async rank parity on physical phones and run two independent integration trials before a standalone SDK decision. Keep the existing app data intact while evaluating a SQLite-backed adapter.

## E05 · Expo SQLite reference · 15 December 2026

Completed locally in the example app on macOS arm64 with expo-sqlite 58.0.19. Both Release QA builds ran the shared 13-step fixture and reached 100,000 short invoices on SQLite. The Rust JSON path reached its admission limit on this dataset. [Method and measurements](VALIDATION.md#e05-storage-comparison). The default app still uses the Rust session. No migration or dual writes.

Passed 15 acceptance tests with Node 26.8.2, the Python probe, the desktop 100k stress run, 15 Jest tests, lint, TypeScript checks, package build, 47 Rust tests in debug and release, formatting and Clippy. Restored regular Android and iOS simulator Release builds. Remote CI and physical phones remain unverified.

Next is E06. Run a competing library on the same fixtures, record glue code, setup time, unsupported behavior and latency. E04 full ranking parity on physical devices and the E07 offline lifecycle recording remain open. Before adopting a store, compare equivalent transaction sizes and durability, common terms, long passages, forced termination and low-memory behavior.

## Sprint review · 15 December 2026

E01–E03 complete locally. The native session now runs the shared invoice fixture. The demo uses lookupInvoice for invoice queries and verifies the returned document after edits. [Regression checks](VALIDATION.md#invoice-regression) passed. E04 still needs full ranking parity on physical phones. E07 still needs a recorded offline lifecycle including deletion.

At review time the next local task was E05 in the [original plan](../PLAN.md). Run the same fixture on an isolated Expo SQLite adapter. Compare cold open, writes, query latency and peak process memory with JSON at equal corpus sizes. Include high vocabulary diversity, interrupted writes, stale revisions and switching accounts while a request is pending. Then run E06 before choosing the long-term storage engine.

## Workspace memory and Unicode · 15 December 2026

R02 adds NFKC and an optional Ukrainian day-form analyzer. Exact code metadata stays byte-exact. Shared document IDs reduced the isolated Android Rust test's peak RSS from 56.1 to 35.0 MiB. The native workspace checks a weighted budget before loading or writing a section. JavaScript applies backpressure at 32 pending operations. [Mobile measurements](VALIDATION.md#workspace-memory) include the complete Expo Release processes, with 10,000 synthetic documents and 150 queries each. Physical low-memory devices remain unverified.

44 Rust tests in debug and release, Clippy, formatting, 14 Jest tests, six acceptance tests, the Python probe, lint and TypeScript checks passed. Rebuilt six Rust mobile targets and restored normal Android and iOS Release builds after the separate stress runs.

## Milestone 7.3 · Native keyword search and editable library

The local Expo module exposes openEvidenceKit, upsert, search, remove and close. A native session owns the index until close or account change. Documents and tombstones persist on disk. Queries return owned whole-section citations. The API supports abort signals, required codes and deterministic BM25 ranking. The separate packed vector store uses eight-row contiguous tiles with compiler-generated ARM64 NEON instructions. See [decisions 013–015](DECISIONS.md) and [validation](VALIDATION.md).

The review recorded in [REVIEW-ISSUES.md](REVIEW-ISSUES.md) covered the existing implementation, MIT licensing and future launch criteria. R01 now has a regression test and Criterion results for three corpus sizes. R10 was already resolved. The comparison with react-native-rag remains a documentation review, pending an actual E06 trial.

Release builds ran on iPhone 17 Simulator with iOS 26.5 and Pixel 8 Pro emulator with Android API 35. Verified the iOS library and native glass styling, Android keyword ranking and the separate 10K benchmark. All 25 IDs and scores agreed. The older Android measurements below used a previous implementation.

Local checks passed for 40 Rust tests in debug and release, formatting, Clippy, Python probe, six TypeScript acceptance tests, 12 Jest tests, Expo build, lint and example type checking. Rebuilt native libraries for six mobile targets.

The [final packed store](../research/packed-revisions.json) passed 1,200 paired comparisons after deletion compaction. At 250K, p50 fell from 27.16 to 11.13 ms and p95 from 32.15 to 12.12 ms. A [separate comparison](../research/packed-comparison.json) matched all 400 Node rankings with p50 of 11.06 ms in Rust and 130.95 ms in Node at 250K.

## 14 December 2026

## Performance review and Android release check

Compared with `b94b5c7` over three pairs of desktop runs. At 250K, Rust p50 fell from 71.85 ms to 25.36 ms and p95 from 73.81 ms to 26.51 ms. All 1,200 ordered top-five comparisons matched exactly. An independent comparison with the optimized Node reference matched 400 lists. [Measurements and reproduction](VALIDATION.md#exact-scan-review) cover citation and hybrid retrieval, the scalar reference and overlap fallback. See [decision 011](DECISIONS.md) and the [Ukrainian guide](GUIDE.uk.md) with a runnable Rust invoice example.

Fixed Android release shrinking for JNA and generated UniFFI bindings. Added total stage time, shared frame waits and cancellation while callbacks are suspended. The [R8 release build](VALIDATION.md#android-release-comparison) passed eight comparisons across all four sizes on the Pixel emulator and recovered after a background cancellation. Rebuilt six Rust mobile targets and verified Swift and Kotlin host bindings. The revised iOS app and physical devices have not been tested.

## Mobile benchmark playground

The original Android debug client completed 1K, 10K, 100K and 250K comparisons and a manual stop. The iOS simulator completed 10K. All seven completed comparisons matched the ordered top-five IDs and scores on five queries. See [recorded data](../research/mobile-debug.json) and [methodology](VALIDATION.md#mobile-comparison).

## Scale and correctness review

All 400 host query runs matched on ordered IDs and score tolerance up to 250,000 vectors. See [validation](VALIDATION.md) for methodology, SQLite results and edge cases. CI now runs the Rust, Expo wrapper and reference suites. The demo combines a host benchmark replay and mobile integration screenshots.

## Milestone 7.2 complete · Expo calls Rust

Both ARM64 development clients passed the similarity and dimension mismatch checks. See [the build instructions](../packages/expo-evidence-kit/README.md) and [screenshots](VALIDATION.md). The module uses Expo AsyncFunction with generated UniFFI bindings. Three wrapper tests passed.

## Milestone 7.1 complete · UniFFI bindings

Committed Milestones 3–6 as be16740. Baseline checks passed for Rust, Python, TypeScript, Jest and the playground. The new evidence-ffi crate exposes cosine similarity with typed errors. Both generated language bindings passed macOS smoke tests. Six mobile release libraries exported the expected function. See [decision 008](DECISIONS.md) and [reproduction commands](VALIDATION.md).

## Milestone 6 complete · E02

The standalone module and its example development client passed the multilingual native probe on iOS and Android emulators. Clean npm installs, TypeScript checks, lint and two wrapper tests passed. See the [build record](VALIDATION.md) and [module README](../packages/expo-evidence-kit/README.md).

## Milestone 5 complete · E01

The TypeScript comparison contract, reusable fixture runner and desktop SQLite reference passed strict checking and all three tests locally. The runner completed 13 steps with seven result assertions. See [decision 006](DECISIONS.md). Exact invoice extraction handles the multilingual fixture questions. Semantic retrieval remains untested by this runner.

## Milestone 4 complete · Hybrid ranking

Added external candidate fusion and hybrid vector scans with required document codes and per-channel rank explanations. See [decision 005](DECISIONS.md) and [Criterion results](VALIDATION.md). Keyword generation and code extraction remain host responsibilities.

## Milestone 3 complete · Evidence ranking (E03)

Baseline commit `2f2c46e` passed all 13 original tests. Added multi-chunk exact retrieval and pure candidate ranking against an active workspace snapshot. Results include validated original quotes, anchors, byte ranges, chunk IDs and revisions. See [decision 004](DECISIONS.md) and [benchmark](VALIDATION.md).

## Milestone 2 complete · In-memory exact top-K

Added workspace-specific stores, normalized document vectors, idempotent updates, conflict and stale revision errors, deletion tombstones and deterministic search. See [decision 003](DECISIONS.md) and [host comparison](VALIDATION.md). Ordered top-5 IDs matched Node at 1k, 10k and 100k vectors.

## Rust core foundation complete

Added the Cargo workspace, evidence-core vector module, typed errors, eight unit tests and Criterion benchmarks. [Decision 002](DECISIONS.md) covers borrowed f32 inputs, f64 arithmetic and zero handling. The SQL reference and research remain independent.

## Verified locally

- Apple Silicon macOS, rustc and Cargo 1.100.1, Node 22.13.0, Xcode 26.5, cargo-ndk 4.1.2. Android SDK lists NDK 23.1.7779620, 26.1.10909125, 27.0.12077973 and 27.1.12297006.
- Python probe, six TypeScript acceptance tests, nine Jest tests, Expo build and lint and example type checking passed. Rust formatting, 34/34 tests in both debug and release (8 math, 8 store, 15 evidence and 3 FFI) and all-target, all-feature Clippy with warnings denied passed. All four [host benchmarks](VALIDATION.md) ran.
- From rust/ the following release library build passed.

```sh
cargo build --release --lib \
  --target aarch64-apple-ios --target aarch64-apple-ios-sim --target x86_64-apple-ios \
  --target aarch64-linux-android --target armv7-linux-androideabi --target x86_64-linux-android
```

## Limitations and next steps

The native API currently searches whole sections. Hybrid chunk ranking and vector persistence remain separate work. There is one JSON file per document and opening a workspace rebuilds postings. Cancellation suppresses late replies but cannot preempt synchronous native work. No calibrated semantic relevance threshold, physical-device performance run, heap profiler run or remote CI verification yet.

In the engineering backlog, R03 and R04 cover shared owned ranking and a typed UniFFI boundary. R05 covers storage scaling and durability. Keep the fixture contract and account isolation checks throughout.
