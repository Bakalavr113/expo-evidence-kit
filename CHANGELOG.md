# Changelog

## Unreleased

- Exact lookup refuses a suffix or prefix joined by a dash, such as `INV-418—2`, and accepts any punctuation around a code, such as `№INV-418`.

- Check both sides of exact codes, preserve verified model files after runtime failures and retry Android workspace opens during teardown.
- Retry deferred log truncation after writes and allow backfill or a repeated write to repair malformed vector bytes.

- Import benchmarkBatch, probeAsync, cosineSimilarity and residentMB from `expo-evidence-kit/diagnostics`.

- Run semantic CI on persisted workspaces and remove Snapshot. Reject blank or duplicate chunk ranges and suppress overlapping hybrid results.

- Reserve packed vectors to the loaded row count and shrink after large deletions.

- Supported citations now distinguish exact codes and verified answers. Added explicit gate and embedding model changes.

- Share concurrent model downloads, recheck cached digests, clean retired files and release Android resources asynchronously. Web reports native features as unavailable.

- Refuse ambiguous code continuations, deduplicate query terms and allow writes to repair corrupt vector rows. Embedding settings cannot override other workspace options.

- **Breaking:** removed the import of v1 JSON workspaces with `migrationSkippedCodes()` and `deleteV1Archive()`. The format was never released.
- **Breaking:** keyword `search` returns `candidates` instead of `supported`. Only an exact code or an accepted `verify` is `supported`. The demo labels unverified matches.
- Added the answerability gate: `openEvidenceKit({ gate })` stores it and `verify(queryId, scores)` returns one supported citation or refuses. `UNIMPLEMENTED` is gone.
- Added an optional on-device reranker with `openReranker`, `rerankerAvailable` and `compactReranker`. Enable it with the config plugin option `reranker: true`. It downloads a 303 MB model on first use.
- Refusals from hybrid search no longer report zero excluded sources when they did not count them.

- Added date-aware `missingVectors`, bounded `setVectors` and `hybrid` to Expo. Hybrid retrieval combines OR keywords with optional exact vector search and returns unverified candidates with channel ranks. Keyword and literal lookups can proceed during vector loading. Writes and workspace switches invalidate old query IDs. Equal scores follow document order on every device. Ordinary words that resemble a code, such as ПДВ-20 or Expo-2026, stay searchable. `setVectors` reports the index of an unusable update.

- **Breaking:** removed `rankEvidence` and the `lookupInvoice` alias before the first release. Use `search` and `lookupCode`.
- A write that would hide a revision scheduled for a later date now fails with `SCHEDULED_CONFLICT`. Date the change, or pass `supersedeScheduled`.
- Added `compact(asOf)`, which erases unreachable revisions and their text from disk. Replaced text leaves the index as soon as no date can reach it, so old revisions no longer affect ranking or speed.
- Keyword search treats ', ’ and ʼ as the same apostrophe and keeps vowel signs inside words. Existing databases are upgraded on first open.
- Refused code lookups report `ambiguousDocuments`. Repeating a write with a vector fills a missing one or fails with `CONFLICT`.
- Closing a workspace removes its write-ahead log. The example app disables Android backup.

- Added an effective date to `read` and optional `excludedDeleted` and `excludedSuperseded` counts to refusals. Keyword search omits the counts because it does not compute them. A failed or repeated open always releases the previous workspace.
- Replaced JSON search requests with a typed UniFFI workspace on iOS and Android. Added atomic `apply` for up to 100 changes, indexed errors, effective dates, `asOf` and the candidates and verification interface. Verification awaits T6.
- Exposed `CONFIG_MISMATCH` separately from invalid workspace names and rejected empty code prefixes. Added native fixture checks and batched 100k E05 measurements on both virtual devices.

- Added per-workspace `codePattern`, `lookupCode` and atomic `changeCodePattern` with a removed-posting count. Existing invoice apps keep their default. The Purchasing example demonstrates alphanumeric purchase orders.

- Switched the native search session and demo library to the SQLite workspace store.
- Added crash-safe staged creation, one-time embedding configuration, indexed citation metadata reads and atomic vector backfill. Restored case-insensitive demo ID and invoice prefix input, corrected the SIGKILL writer test and extended the E05 probe to measure opens after app relaunch. Added compaction to the T5 brief.

- Added the standalone SQLite workspace store with atomic revision batches, effective dates, tombstones, FTS5 maintenance and exact code citations. The Expo module still uses v1.

- Added effective-dated revisions to the semantic fixture and evaluators, recorded reranker gate scores for model-free replay, a test-first evidence-store skeleton with ignored acceptance tests, Codex task briefs, a CI semantic guarantee check and device benchmark scripts.
- Ran the Release comparison on a physical iPhone 14 Pro: identical results at all sizes and a 14 ms Rust scan against 1.75 s in Hermes at 250,000 vectors. QA builds can auto-run the comparison and store reports in the app container.
- Added the R12/R17 design: one SQLite store per workspace opened by Rust, hybrid OR-BM25 and vector candidates, and a host-run cross-encoder gate before evidence is marked supported.
- Expanded the semantic fixture to 73 queries with hard negatives and a calibration/test split, and compared cosine and cross-encoder answerability gates. bge-reranker-v2-m3 and the smaller mmBERT-based multilingual-reranker-small produced no false support on the held-out split.
- Added a 37-query semantic and multilingual fixture, a pinned host embedding script and a core evaluation example. Vector Hit@3 was 28/28 with zero leaks or stale citations; raw similarity could not detect unanswerable questions.
- Compared exact vector search with sqlite-vec 0.1.9. All 400 top-five lists matched Rust, and Rust was 6.8 times faster at 250,000 vectors on the host.
- Added the E06 reproducible host comparison of Rust lexical retrieval, SQLite FTS5 and react-native-rag metadata lookup.

- Added an isolated Expo SQLite reference adapter with FTS5, atomic invoice batches, indexed codes, durable tombstones, bounded requests and a 100,000-document storage probe.

- Added lookupInvoice to the native session and Expo API. The demo now withholds ambiguous invoice results and verifies the saved revision. Added fixture replay and interrupted-write regression tests.

- Added NFKC text analysis, optional Ukrainian day forms, shared document IDs, workspace admission checks, queue backpressure and a reproducible mobile memory workload.
- Added persistent native keyword search, revision-scoped citations, exact code filters, workspace invalidation and an editable example library.
- Ranked lexical matches by BM25 before limiting results and added lexical benchmarks.
- Packed vector rows into contiguous eight-lane tiles with explicit tie handling, deletion compaction and ARM64 auto-vectorization.
- Added native Liquid Glass controls on supported iOS devices and a translucent fallback with safe-area-aware navigation.

- Released the project under the MIT License. Third-party notices (Expo template, UniFFI MPL-2.0) are retained.
- Added a code review issue list (docs/REVIEW-ISSUES.md), a react-native-rag v0.11.0 gap analysis and testable positioning hypotheses in the research notes.
- Accelerated exact vector scans, citation selection and hybrid fusion. Added paired Rust revision measurements and optimized the TypeScript comparison.
- Separated total mobile run time from scan latency, reduced unnecessary frame waits and fixed cancellation when frames stop.
- Added Android R8 consumer rules for JNA and generated UniFFI bindings.
- Added a runnable Ukrainian invoice example, a Ukrainian guide and regression tests for score parity, overlap fallback, fusion and mobile scheduling.

- Added a standalone Rust workspace with validated dot product, magnitude, cosine similarity and L2 normalization.
- Added vector unit tests, Criterion benchmarks and a desktop baseline.
- Added workspace-scoped exact top-K retrieval with revision checks, tombstones and deterministic ties.
- Added matching synthetic Rust and TypeScript search benchmarks at three corpus sizes.
- Added multi-chunk evidence snapshots, deterministic ranking, overlap suppression and UTF-8 source citations.
- Added hybrid vector and keyword ranking, per-channel rank traces and required canonical document codes.
- Added a TypeScript adapter contract, SQLite desktop reference and CI checks for the synthetic acceptance sequence.
- Added a private Expo module and local iOS and Android playground with an asynchronous native diagnostic.
- Added evidence-ffi, reproducible UniFFI binding generation and Swift and Kotlin host smoke tests for cosine similarity and typed errors.
- Connected Expo cosineSimilarity to Rust on iOS and Android with stable vector error codes.
- Compared 400 exact-search results across Rust and Node up to 250,000 vectors and added a video and architecture diagram.
- Fixed signed-zero tie ordering, malformed SQLite input handling and ambiguous invoice lookup. Extended regression coverage and CI.
- Added a bounded mobile Rust and TypeScript comparison with result verification, JS frame timing, sampled RSS, cancellation and an Android recording.
