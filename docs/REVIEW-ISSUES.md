# Review issues · Rust core and FFI

Code review of 14 Dec 2026 against the working tree on `feature/rust-core` (after `b94b5c7`). At review time `cargo test --workspace` (39 tests) and `cargo clippy --workspace --all-targets -- -D warnings` passed.

Each issue stands alone. Work them in the order listed unless a dependency says otherwise. Follow [AGENTS.md](../AGENTS.md):

- Write tests first.
- Keep the core offline and free of React Native.
- Record trade-offs in [DECISIONS.md](DECISIONS.md), progress in [PROGRESS.md](PROGRESS.md) and changes in [CHANGELOG.md](../CHANGELOG.md).
- Run `cargo fmt --all`, `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` from `rust/` before finishing.
- Use one conventional commit per issue on a feature branch.

Line numbers refer to the reviewed tree and may drift.

## Status after the second review · 15 Dec 2026

| Issue | State |
|---|---|
| R01 BM25 | Done |
| R02 Unicode | Done. The Ukrainian analyzer covers only day forms, which is enough for the fixture but is not general morphology. |
| R03 unified engine | Superseded by R12 and R17 |
| R04 typed FFI | Superseded by R13 |
| R05 storage | Superseded by R12 |
| R06–R09 | Open, lower priority. Revisit R06 and R07 after R17 measurements. |
| R10 license | Done (MIT) |
| R12–R18 | New. The direction is described below. R15 and R16 have a host pass (73 cases with a calibration/test split). R17 must include the reranker margin gate from decision 021 and measure its cost on phones. |
| R11 launch post | Last step |

**Tasks:** [CODEX-TASKS.md](CODEX-TASKS.md) turns the design into seven briefs with ignored acceptance tests in `rust/crates/evidence-store/tests`.

**Design:** [DESIGN-R12-R17.md](DESIGN-R12-R17.md) specifies the schema, write and query paths, answerability gate, migration and work order for R12, R13, R14 and R17. Follow it; record deviations in DECISIONS.md.

**Direction for R12–R18.** E06 and decision 019 showed two things:

- Rust is faster than SQLite on every query class, but SQLite wins on cold open, memory and durability.
- Two stores with the same revision logic, the Rust JSON session and the Expo SQLite adapter, now duplicate each other.

The research question is not "Rust vs SQLite". It is: *which simplest architecture guarantees that an offline answer cites the current source in the authorized workspace, including for semantic queries?* Therefore:

1. Use one store: SQLite, opened by Rust.
2. Give Rust a clear role: vectors, hybrid ranking and citation validation.
3. Add semantic evaluation.
4. Compare with sqlite-vec and react-native-rag on the same contract.

**Before starting R12:** the working tree held about 50 uncommitted files from R01, R02, E05, E06 and the license work. Make sure that work is committed in topic commits before changing storage.

---

## R01 · Keyword search returns alphabetical IDs, not relevance order

**Implemented locally 15 December 2026.** See [measurements](VALIDATION.md#search-api-and-lexical-ranking--15-december-2026) and decision 014. The original finding follows.

**Severity:** high (wrong results).
**Files:** [rust/crates/evidence-core/src/lexical.rs](../rust/crates/evidence-core/src/lexical.rs), [rust/crates/evidence-ffi/src/search.rs](../rust/crates/evidence-ffi/src/search.rs)

**Problem.** `LexicalIndex::search` intersects `BTreeSet<String>` posting lists, then calls `.take(limit)` on the smallest set (lexical.rs:71-76). With `limit = 5` the caller gets the five matches that sort first by ID, not the five best matches. Postings store only document IDs, so there is no term frequency or document length to rank with.

**Fix direction.**
- Store a term frequency per posting and a token count per document.
- Score the intersection with BM25 (k1 = 1.2, b = 0.75 as defaults; record the choice in DECISIONS.md).
- An exact code match (`codes` postings) must still act as a hard filter, not a score boost.
- Break ties by ascending ID so the order stays deterministic.
- Keep the AND semantics unless a decision record says otherwise.

**Done when:**
- A test with three documents shows that the one with more query-term occurrences in shorter text ranks first, even though its ID sorts last.
- A test shows that `limit` truncates after ranking, never before.
- Existing lexical and `search.rs` tests still pass.
- A Criterion benchmark for lexical search at 1k, 10k and 100k sections exists under `benches/`.

## R02 · No Unicode normalization or morphology in tokenization

**Implemented locally 15 December 2026.** NFKC with optional conservative Ukrainian day-form matching. See decision 016. Broader morphology, including Hebrew prefixes, remains untested.

**Severity:** high for the multilingual pitch.
**Files:** [lexical.rs](../rust/crates/evidence-core/src/lexical.rs) (`tokens`)

**Problem.** `tokens` splits on non-alphanumeric characters and lowercases. Without NFC/NFKC normalization, a precomposed and a decomposed form of the same letter never match. Ukrainian inflection does not match either (`днів` vs `дні`, `днями`), and neither do Hebrew prefix letters (ה, ו, ב, ל, מ, ש, כ).

**Fix direction.**
1. Apply NFKC plus lowercase to both indexed text and queries. Add `unicode-normalization` and justify the dependency in DECISIONS.md.
2. Add an optional, replaceable per-language analyzer, for example a `trait Analyzer`, so that stemming stays outside the default path and the core remains model-free. As the first implementation, offer a simple suffix-stripping stemmer for Ukrainian, or prefix n-grams. Document which one you chose and why.
3. Never normalize or stem `codes`. Codes are byte-exact by contract.

**Done when:**
- A test shows that a decomposed `й` (`и` + U+0306) matches a precomposed `й`.
- A Ukrainian test shows that `днів` finds a section containing `дні`, once the analyzer is enabled.
- A test confirms that `INV-418` never matches `INV-4180`.
- The fixture questions in [fixtures/cases.json](../fixtures/cases.json) still pass.

## R03 · Three disconnected engines; cited ranking is unreachable from the app

**Severity:** high (architecture).
**Files:** [store.rs](../rust/crates/evidence-core/src/store.rs) (`VectorStore`), [evidence.rs](../rust/crates/evidence-core/src/evidence.rs) (`Snapshot`), [search.rs](../rust/crates/evidence-ffi/src/search.rs) (`SearchSession` + `LexicalIndex`)

**Problem.**
- `VectorStore` is a mutable in-memory vector index with revision tombstones.
- `Snapshot` is a separate, immutable structure that does hybrid ranking and citations, but borrows `&'a str` text and is not exposed through FFI.
- `SearchSession` persists sections and does keyword search only, with whole-text hits.

The product's main value, revision-scoped hybrid ranking with byte-range citations, cannot be called from Swift, Kotlin or JS.

**Fix direction.** Design one owned workspace engine in `evidence-core`. It should own:
- sections with anchors;
- chunks with byte ranges;
- the lexical index from R01 and R02;
- the packed vector tiles from `VectorStore`;
- the revision and tombstone state.

Expose `upsert`, `remove`, `keyword_search`, `vector_search` and `hybrid_search(query_text, query_vector?, codes, limit) -> Outcome`. Reuse `fusion.rs` and `select`. Keep `Snapshot` only if a borrowed, read-only view is still needed, and document why. Write the design in DECISIONS.md before coding.

**Done when:**
- One Rust integration test runs the INV-418 sequence from `fixtures/cases.json` end to end through the new engine: write revision 1, search, write revision 2, switch workspace, delete, search. The result is "insufficient evidence" after deletion.
- The engine is reachable through FFI (see R04).

## R04 · FFI is a stringly typed JSON protocol

**Severity:** medium.
**Files:** [search.rs](../rust/crates/evidence-ffi/src/search.rs) (`SearchSession::execute`), Swift/Kotlin wrappers in `packages/expo-evidence-kit/{ios,android}`, [src/ExpoEvidenceKitModule.ts](../packages/expo-evidence-kit/src/ExpoEvidenceKitModule.ts)

**Problem.**
- `execute(root: String, request: String) -> String` hand-parses JSON requests and returns `{"value"}` or `{"error": &'static str}`. This bypasses what UniFFI provides: typed records, enums and errors in Swift and Kotlin.
- `root` is passed on every call, even after a workspace is open, so two calls can disagree about the storage root.
- The handle/generation scheme lives inside an untyped protocol.

**Fix direction.**
- Replace it with `#[derive(uniffi::Record)]` request and result types, a `#[derive(uniffi::Error)]` error enum (`Invalid`, `Stale`, `Conflict`, `Busy`, `Closed`, `Corrupt`, `Io`) and a `#[uniffi::Object]` workspace handle created by `open(root, workspace)`. Calls on a closed handle return `Closed`.
- Keep bulk vectors out of JS. Pass vectors as `Vec<f32>` only for queries.
- Keep all calls off the UI thread (Expo `AsyncFunction`).
- Regenerate the bindings with the pinned UniFFI version.

**Done when:**
- The existing `search.rs` tests are ported to the typed API.
- Swift and Kotlin host tests (see [VALIDATION.md](VALIDATION.md#e04-part-1--binding-smoke-tests)) compile and pass against the regenerated bindings.
- The TS module exposes typed functions with no `JSON.parse` of native replies.

## R05 · Storage format does not scale, and rename durability is incomplete

**Open.** [E05](VALIDATION.md#e05-storage-comparison) measures an isolated SQLite alternative. The current native JSON writer and vector store are unchanged.

**Severity:** medium.
**Files:** [search.rs](../rust/crates/evidence-ffi/src/search.rs) (`Workspace::open`, `Workspace::write`)

**Problem.**
1. Each document is one JSON file, and `open` reads and parses every file. 100k documents means 100k files and a slow cold start.
2. After `fs::rename(tmp, path)` the parent directory is not fsynced, so on POSIX the rename can be lost after a power failure.
3. Hits always return `"start": 0, "end": text.len()` (search.rs:157-158), so chunk-level byte ranges are lost at this layer.
4. Vectors are not persisted anywhere. `VectorStore` is memory-only.

**Fix direction.**
- Short term: fsync the directory after the rename on Unix and add a test helper.
- Then pick a durable format and record the choice in DECISIONS.md. Options are SQLite through `rusqlite` with WAL, or an append-only log with periodic compaction plus a binary vector file.
- Persist chunks with their byte ranges, and return those ranges in hits.
- Measure cold open at 1k, 10k and 100k sections before and after.

**Done when:**
- Reopening after a simulated crash (kill between write and rename) keeps either the old or the new revision, never a partial one.
- Cold open at 100k sections is measured and recorded in PROGRESS.md.
- Hits carry real chunk ranges that `quote == text[start..end]` verifies.

## R06 · `Snapshot::search` allocates one result per chunk per query

**Severity:** medium (performance and memory).
**Files:** [evidence.rs:217-243](../rust/crates/evidence-core/src/evidence.rs#L217-L243), [fusion.rs](../rust/crates/evidence-core/src/evidence/fusion.rs) (`hybrid_search`)

**Problem.** `scan` pushes a `Scored` for every eligible chunk into a `Vec`, then `select` partitions it. At 250k chunks that is about 250k structs allocated per query. `VectorStore::search` already keeps a bounded top-K list instead. `hybrid_search` must rank every chunk for reciprocal rank fusion, so it legitimately needs the full order. `search` does not.

**Fix direction.**
- For plain `search`, keep a bounded candidate buffer of `limit × 2`, matching the existing prefix heuristic in `select`. Fall back to a full scan only when overlap suppression removes too many candidates.
- For `hybrid_search`, consider fusing only the semantic top-N (for example 200) plus all keyword hits. Record the recall trade-off in DECISIONS.md.

**Done when:**
- Results are identical to the current implementation on the existing tests and on a 10k randomized property test.
- A Criterion benchmark shows the change at 10k and 100k chunks.

## R07 · Memory footprint of float32 vectors in RAM

**Severity:** medium (mobile viability).
**Files:** [store.rs](../rust/crates/evidence-core/src/store.rs)

**Problem.** 250k × 384 × 4 bytes ≈ 384 MB resident, which exceeds comfortable mobile budgets, and nothing persists across restarts (see R05).

**Fix direction.** Measure first, as AGENTS.md requires:
- Option 1: store vectors in a file and memory-map them.
- Option 2: evaluate int8 scalar quantization, with an exact float32 rescore of the top `limit × 4`.
- Report recall@5 against the exact baseline and resident memory at 100k and 250k.
- Do not switch defaults without a DECISIONS.md entry.

**Done when:** a research JSON under `research/` records memory, latency and recall for each option.

## R08 · f64 accumulation costs scan speed for parity users do not need

**Severity:** low (performance trade-off).
**Files:** [store.rs](../rust/crates/evidence-core/src/store.rs) (`tile_scores`), [vector.rs](../rust/crates/evidence-core/src/vector.rs) (`UnitVector::scan`)

**Problem.** Scores are accumulated in f64 to match the TypeScript reference bit for bit. f32 accumulation lets NEON process twice as many lanes. Ranking does not need bit parity with JS. Parity tests could use a tolerance instead.

**Fix direction.**
- Add an f32-accumulating variant behind a feature flag or a separate function, and benchmark both.
- If you adopt f32, change parity checks to compare IDs exactly and scores within 1e-5, and resolve near-ties deterministically.
- Record the decision.

**Done when:** a benchmark comparison at 10k, 100k and 250k is recorded, and the decision is written down.

## R09 · Small code-quality items

**Severity:** low.

- `UnitVector::scan` (vector.rs:107-112) scores the trailing incomplete group with `dot_product`, which re-checks `is_finite` per element. The full-group path does not. Inputs are already validated by `UnitVector::new`, so use the unchecked path for the tail too and keep a single code path.
- Several names are very short (`s`, `c`, `p`, `q`, `ws`) in non-trivial functions in `evidence.rs` and `search.rs`. Rename them where the scope is longer than a few lines.
- `Hit::workspace` in store.rs references the store's single workspace on every hit. Either drop it or document why callers need it.

**Done when:** behaviour is unchanged, and tests and clippy are clean.

## R10 · No project license · resolved 14 Dec 2026: owner chose MIT

Resolved: the owner chose MIT. `LICENSE` is at the repository root, `package.json` and both crates declare MIT, and the README states the license. Remaining for the owner: set the GitHub repository description and topics, and rename the old account nickname. The original finding is kept below for history.

**Severity:** blocker for any external adoption.

**Problem.** README states "No project license has been selected." On 14 Dec 2026 the GitHub API reported `StasReeco/expo-evidence-kit` as **public with no license and no repository description**. Public code without a license is "all rights reserved": people can read it, but nobody can legally use, fork or contribute to it. The only license file is `packages/expo-evidence-kit/EXPO-TEMPLATE-LICENSE`, which covers the Expo template, not this project.

**Action for the agent:** do not add a license file. List the candidate options in DECISIONS.md and leave the choice to the repository owner:

- MIT or Apache-2.0 for maximum adoption.
- Apache-2.0 core plus a commercial license for a future sync service.
- BSL for a source-available commercial path.

Also propose a one-line GitHub repository description and topics (`react-native`, `expo`, `rust`, `uniffi`, `offline-first`, `rag`) for the owner to set.

## R12 · One store: Rust opens SQLite directly, and the JSON session goes away

**Severity:** high (duplicated logic, double bug surface).
**Files:** [rust/crates/evidence-ffi/src/search.rs](../rust/crates/evidence-ffi/src/search.rs), [example/sqliteAdapter.ts](../packages/expo-evidence-kit/example/sqliteAdapter.ts), [example/library.ts](../packages/expo-evidence-kit/example/library.ts), Swift and Kotlin modules

**Problem.**
- The Rust JSON session (one file per document, an in-memory index rebuilt on every open, a weighted memory budget that rejects 100k documents) and the Expo SQLite adapter (FTS5, an exact code index, revision triggers) implement the same revision contract twice.
- `openLibrary` migrates data from one into the other.
- In the app's search path, all active rows travel through JS to Rust on every query.

**Fix direction.**
1. Write the design in DECISIONS.md first: schema, transaction boundaries, the migration of existing JSON workspaces, and app size impact.
2. Add `rusqlite` with the `bundled` feature and FTS5 to a new storage module, for example `evidence-store`, or to `evidence-ffi`. Keep `evidence-core` storage-agnostic: ranking and validation take borrowed rows.
3. Port the E05 schema and triggers: one database file per workspace (hex-encoded name), WAL, an external-content FTS5 table, a binary-equality code index, and stale/conflict/idempotent handling in one transaction.
4. Keep the per-workspace writer lock and the generation-based handle invalidation.
5. Search: FTS5 BM25 or the Rust lexical ranker over FTS5 candidates. Choose by measurement against the E06 numbers. Exact codes still act as a hard filter before limiting.
6. Migration: on the first open of a workspace that still has JSON rows, import every row, including tombstones, in one transaction. Then rename the JSON directory to `*.migrated`. Never delete user data automatically.
7. Remove the JSON storage path, the memory budget logic it needed, and the JS→Rust row shuttle in `library.ts`.
8. Measure the app size delta on iOS and Android if `expo-sqlite` stays in the example, because that means two SQLite copies. Record it.

**Done when:**
- [fixtures/cases.json](../fixtures/cases.json) passes through the native module on both simulators, including reopen.
- Opening a 100k-document workspace is measured against E05 and is not slower.
- A crash test (kill during a write) leaves the old or the new revision, never a partial one.
- Migration of an existing JSON workspace is tested, including tombstones.
- Only one implementation of revision rules remains in the repository, apart from the desktop reference in `tools/`.

## R13 · Typed UniFFI boundary (supersedes R04)

**Depends on:** R12.

Replace `execute(root, json) -> String` with:
- UniFFI records for sections, citations and results;
- an error enum (`Invalid`, `Stale`, `Conflict`, `Busy`, `Closed`, `Corrupt`, `Io`);
- a `Workspace` object returned by `open(root, name, options)`.

Keep all calls in Expo `AsyncFunction`. The JS API in `src/search.ts` keeps its current shape, so the example app changes minimally. Remove `serde_json` from the FFI crate if nothing else needs it.

**Done when:** the Swift and Kotlin host tests and the Jest wrapper tests pass against regenerated bindings, and no native reply is parsed with `JSON.parse`.

## R14 · Remove invoice-specific logic from the core

Implemented in T4. See [decision 026](DECISIONS.md#026--change-exact-code-patterns-explicitly) and the [virtual device checks](VALIDATION.md#t4-configurable-codes).

**Files:** [lexical.rs](../rust/crates/evidence-core/src/lexical.rs) (`invoice`, hard-coded `"INV-"`), `sqliteAdapter.ts` (`/^INV-[0-9]+$/`), [library.ts](../packages/expo-evidence-kit/example/library.ts)

**Problem.** A general retrieval library must not know about invoices.

**Fix direction.** Replace `invoice()` with `resolve_code(query, pattern)`, where a host-supplied code pattern is set per workspace at open. A small struct `{ prefix, body: digits | alnum }` avoids a regex dependency. Keep byte-exact equality, ambiguity rejection and boundary rules, and keep the invoice fixture working through configuration.

**Done when:** the existing invoice boundary tests pass through the configured pattern, and a second pattern, for example `PO-` with alphanumerics, has its own tests.

## R15 · Semantic and multilingual acceptance cases

**Depends on:** nothing, so this can run in parallel with R12.

**Problem.** The contract only tests exact codes and literal words. The project claims evidence retrieval for paraphrased and multilingual questions, but nothing measures that.

**Fix direction.** Extend the fixtures, synthetic only, in a new file or a new section of `fixtures/cases.json`. Add:

- paraphrases with no shared keywords ("when do I have to pay" → "due within 30 days");
- Ukrainian and Hebrew questions about English passages, and the reverse;
- near-duplicate distractors from another workspace;
- a stale revision that is semantically closer to the query than the current one;
- a deleted source whose closest semantic neighbour is unrelated, where the expected result is `insufficient_evidence`.

Label each case with a query class. Extend [contract.mts](../tools/acceptance/contract.mts) with per-class metrics: recall@k, correct abstention, wrong-workspace leaks (must be 0) and stale citations (must be 0).

**Done when:** at least 40 labelled semantic cases exist, the desktop reference runs them, and keyword-only baselines are recorded so that later gains are measurable.

## R16 · Replaceable embedding provider

**Depends on:** R15.

**Fix direction.**
1. Define an embedding interface on the host side: text in, `f32` vector out, with model ID and dimension.
2. For the evaluation, pin one small multilingual sentence model at 384 dimensions, so the existing benchmarks stay comparable. Record the exact model, revision, license and tokenizer in DECISIONS.md.
3. Precompute fixture embeddings on the host with a script under `tools/`. Committing computed vectors for synthetic text is allowed. Never commit model weights (AGENTS.md); download them to a git-ignored cache.
4. Keep the provider replaceable for later on-device inference (ExecuTorch or ONNX Runtime). Do not add a mobile runtime in this issue.

**Done when:** a reproducible command produces the fixture vectors with a checksum, and the store records the model ID per workspace. Queries with a mismatched model ID are rejected.

## R17 · Vectors in SQLite and hybrid search in Rust

**Depends on:** R12, R16.

**Fix direction.**
- Store chunk vectors as `f32` little-endian BLOBs in the workspace database, in the same transaction as the section revision.
- Chunks carry real anchors and UTF-8 byte ranges, ending the `start: 0` whole-section citations.
- On open, load vectors into the packed tiles from `store.rs`. Measure this against scanning BLOBs per query and against memory-mapping.
- Expose `hybrid_search(text, vector, codes, limit)` using `fusion.rs`: workspace and revision filtering before ranking, exact codes as a hard filter, and an explicit `insufficient_evidence`.
- Calibrate a minimum-evidence rule (a semantic score threshold, fused rank, or both) on R15 cases. Record the chosen values and the false-abstention and false-support rates.

**Done when:**
- R15 cases run end to end through the native path with zero workspace leaks and zero stale citations.
- Per-class recall is recorded against the keyword-only baseline.
- Cold open, memory and p50/p95 at 1k, 10k and 100k chunks are recorded for iOS simulator and Android emulator, and for physical phones if available.

## R18 · Comparison on the same contract: Rust vectors vs sqlite-vec vs react-native-rag

**Depends on:** R15, R16, R17.

**Fix direction.** Run the R15 suite with identical embeddings against three setups:

1. This project (R17).
2. SQLite with the sqlite-vec extension for exact vector search, plus FTS5, with revision triggers from E05.
3. react-native-rag 0.11+ with `OPSQLiteVectorStore` and app glue for workspaces and revisions.

Record per setup:
- correctness per query class;
- lines of glue code;
- setup time;
- unsupported behaviour;
- latency p50/p95;
- cold open;
- peak memory;
- app size delta.

Publish the results in a new `docs/E08.md` and the raw data under `research/`. **Any outcome is a valid result.** If sqlite-vec matches Rust, record that Rust is needed only for fusion and validation, and say so in the README.

**Done when:** the result sheet exists and README and RESEARCH.md state the conclusion.

## R11 · Launch post (final step, owner publishes manually)

**Depends on:** R12–R18 finished and merged to `main` (R01, R02 and R10 are done; R06–R09 are optional).

**Goal.** A LinkedIn post that presents the project as an open-source library for potential employers. It covers the problem, the guarantees, the architecture, the measured results and the comparison.

**Action for the agent:**
1. Re-run the measurements after all changes: [tools/compare.py](../tools/compare.py) and the Android release comparison in [VALIDATION.md](VALIDATION.md#android-release-comparison). Add physical-phone numbers if available.
2. Run the E06 comparison with react-native-rag (see [RESEARCH.md](RESEARCH.md)).
3. Update the draft below with the new numbers and comparison results. Delete any claim that is no longer true, and remove the "still in progress" line if nothing is.
4. Make sure the README opens with the problem and a demo GIF, and that the repository has a license.

Never publish, schedule or send the post. The owner posts it manually.

**Draft (update the numbers before use):**

> An offline app shows a technician a 30-day payment clause. The contract changed to 14 days last week.
>
> I built an open-source library that makes that bug impossible.
>
> **expo-evidence-kit** is a Rust retrieval engine for React Native and Expo apps that search documents offline. The rule is simple: show an answer only if it points to the *current* source.
>
> What it guarantees:
> • Only the active revision is searched. Stale and out-of-order updates are rejected.
> • Accounts never leak into each other: filtering happens before ranking, not after.
> • Every result cites the document, revision, section and exact byte range.
> • When the source is deleted, the app says "no current source" instead of guessing.
> • Exact codes stay exact: INV-418 never matches INV-4180.
>
> Under the hood: Rust core → UniFFI → Swift/Kotlin → Expo Modules. Vectors stay native, and only a small ranked list crosses into JavaScript.
>
> Numbers on synthetic data, 384 dimensions, 250k vectors *(re-measure)*:
> • Exact top-5 search on desktop: 26 ms in Rust vs 123 ms in optimized Node
> • Full run on Android (release build): 0.8 s in Rust vs 12.9 s in Hermes
> A timing is shown only if both engines return identical results.
>
> Compared with react-native-rag on the same acceptance suite: *(insert E06 results: lines of glue code, failed cases, latency)*.
>
> The biggest lesson: the hard part of on-device RAG isn't cosine similarity. It's knowing which text is still true.
>
> Code and demo: [link]
>
> #ReactNative #Expo #Rust #MobileDevelopment #OfflineFirst
