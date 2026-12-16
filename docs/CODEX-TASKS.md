# Codex task briefs · R12, R13, R14 and R17

Each brief below is self-contained and can be pasted as a task. Work them in order. Each task ends with one conventional commit on a feature branch.

## Rules for every task

- Read [AGENTS.md](../AGENTS.md), [DESIGN-R12-R17.md](DESIGN-R12-R17.md) and the decisions it cites before changing code. Record any deviation from the design in [DECISIONS.md](DECISIONS.md).
- The acceptance criteria already exist as tests in `rust/crates/evidence-store/tests/`. Each is `#[ignore = "<task>"]`. A task is done when the tests named in its brief pass **with the ignore removed**. Do not weaken an assertion to make it pass. If a test is wrong, explain why in the commit message and DECISIONS.md.
- **Never** let a model decide eligibility: workspace, revision, deletion and effective date filtering happen before any ranking.
- Never commit model weights, signing settings, provisioning profiles or real data. Fixtures stay synthetic.
- From `rust/`: `cargo fmt --all`, `cargo test --workspace --locked`, `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`, and `cargo run --locked --release -p evidence-store --example semantic`. The example fails on any leak or ineligible citation.
- If the Expo package changes: from `packages/expo-evidence-kit`, run `npm run lint`, `npm test -- --runInBand --watchman=false` and `npm --prefix example run check`.
- Update [PROGRESS.md](PROGRESS.md), [CHANGELOG.md](../CHANGELOG.md) and, with measurements, [VALIDATION.md](VALIDATION.md).

---

## T1 · R12 part 1 · SQLite store with revisions and exact codes

**Goal.** Implement `evidence-store` on SQLite as specified in the design's *Storage layout* and *Write path*, including effective dates (decision 022) and exact code lookup.

**Scope.**
- Add `evidence-core` and `rusqlite` (`bundled`, FTS5 available) to `crates/evidence-store/Cargo.toml`.
- Implement `Workspace::open` (directory `evidence-v2`, hex file name, WAL, `synchronous=FULL`, an exclusive file lock, `meta` with `schema_version` and the configuration; `ConfigMismatch` on reopen with a different configuration).
- Implement `apply` with batch rollback and indexed `Stale`/`Conflict` errors, `revisions`, `chunks`, `codes`, FTS5 triggers and validation before the transaction.
- Implement `query` for the exact-code path (step 2 of *Query path*) and `InsufficientEvidence` counts. Keyword and vector channels come in T5.
- For code matching, use `WorkspaceConfig::code_pattern`. Tokenize the query on the same boundaries as `LexicalIndex::invoice` today.

**Enable and pass.**
- `tests/contract.rs`: `invoice_fixture_replays_through_the_store`, `stale_conflict_and_idempotent_writes_roll_back_the_whole_batch`
- `tests/semantic.rs`: `future_revisions_are_not_eligible_before_their_date`
- `tests/durability.rs`: `killed_writer_never_leaves_a_partial_revision`

**Also.** Add a Criterion bench for `apply` batches of 100 and exact lookup at 1k, 10k and 100k documents, and record the results in VALIDATION.md.

## T2 · R12 part 2 · Migration and one store in the app

**Goal.** Migrate `evidence-v1` JSON workspaces and make the native module use `evidence-store`, removing the JSON storage path.

**Scope.**
- Implement migration and `missing_vectors` as in the design's *Migration from evidence-v1* section.
- In `crates/evidence-ffi/src/search.rs`, replace `Workspace` (JSON files, memory budget, `INDEX_LIMIT`) with `evidence_store::Workspace`. Keep the current JSON request protocol for now (T3 replaces it) and keep error codes compatible: `STALE`, `CONFLICT`, `BUSY`, `CLOSED`, `CORRUPT`, `IO`, `INVALID_*`.
- Remove the row shuttle in `packages/expo-evidence-kit/example/library.ts`: ranking must not need every active row sent from JS.
- The example's separate `sqliteAdapter.ts` (E05 reference) stays, isolated, for comparison.

**Enable and pass.** `tests/migration.rs`: both tests. The existing `evidence-ffi` tests are ported to the store. `native_invoice_fixture` must still pass.

**Also.** Re-run the E05 storage probe on the iOS simulator and the Android emulator at 1k, 10k and 100k. Record cold open, write time and RSS next to the old JSON and SQLite rows. The old run hit `INDEX_LIMIT` at 22,800 documents; this one must reach 100k.

## T3 · R13 · Typed UniFFI boundary

**Goal.** Replace `SearchSession::execute(root, json) -> String` with typed UniFFI objects mirroring `evidence-store`.

**Scope.**
- Use `#[uniffi::Object]` for the workspace, `uniffi::Record`/`uniffi::Enum` for `Change`, `Query`, `Citation` and `Answer`, and `uniffi::Error` for `StoreError`.
- Regenerate the bindings with the pinned UniFFI version (`tools/generate-bindings.sh`) and update the Swift and Kotlin modules to call them from `AsyncFunction`.
- `src/search.ts` keeps its public shape. Add `asOf` to the search options, and add `verify` and the `Candidates` status.
- Expose batched `apply(changes)` to JS through the typed boundary. Send up to 100 changes in one native call and one store transaction. Reject oversized batches, preserve indexed errors and roll back every change on failure. Keep the single-write methods compatible.
- Remove `serde_json` from `evidence-ffi` if nothing else needs it.

**Done when.**
- The Swift and Kotlin host smoke tests pass (VALIDATION.md, *E04 part 1*).
- The Jest tests pass, and no native reply is parsed with `JSON.parse`.
- The example runs the fixture on both simulators.
- Rerun the E05 100k write probe on the iOS simulator and Android emulator using 100 changes per call. Record cumulative write time, reopen and RSS at 1k, 10k and 100k next to the T2 single-write measurements in VALIDATION.md. Verify exact and keyword results after reopening.

## T4 · R14 · Configurable code patterns

**Goal.** Remove invoice-specific logic.

**Scope.**
- Delete `LexicalIndex::invoice` and the hard-coded `"INV-"` from `crates/evidence-core/src/lexical.rs`, `example/sqliteAdapter.ts` and `example/library.ts`. All exact lookups go through `WorkspaceConfig::code_pattern`.
- Provide an explicit code-pattern migration for existing workspaces. Open with the stored pattern, then call `change_code_pattern(new_pattern)` under the exclusive lock. In one transaction validate the new pattern, retain matching codes, remove only nonmatching code postings across all revisions and update `meta.code_pattern`. Return the number of removed postings. Preserve text, vectors, revisions and tombstones. Update the live configuration only after commit. Reopen with the new pattern. A plain mismatched open must still return `ConfigMismatch`. Test INV- to PO-, rollback, reopen, old code rejection and a new PO- write. Hosts must resupply previously omitted codes with a higher revision.
- Reject Unicode lookalikes and fullwidth digits; codes are byte-exact ASCII per the pattern.

**Enable and pass.** `tests/contract.rs`: `exact_codes_are_byte_exact_and_unambiguous`. Add a second pattern (`PO-`, alphanumeric) with its own test.

## T5 · R17 part 1 · Vectors, OR keyword channel and fusion

**Goal.** Hybrid candidates as in the design's *Vector index* and *Query path* steps 3–5.

**Scope.**
- Store chunk vectors as little-endian `f32` BLOBs in the same transaction as their revision. Reject a dimension or model that differs from `meta`.
- `Workspace::compact(as_of)` and the pruning of unreachable chunks already exist (decision 028). Drop the same rows from the tiles after each commit, and test a reopen against the live tiles.
- Give `missing_vectors` an `as_of` date. It currently returns only undated chunks, so a scheduled revision would reach its date without an embedding. Expose `missing_vectors` and `set_vectors` through UniFFI and JS.
- Load tiles in a background task on open. Keyword and code queries must not wait for it. Semantic queries wait, or return `Busy` when the caller does not want to wait.
- The tile scan filters by the eligible (document, revision) set for the query date before scoring.
- Run the keyword channel as FTS5 `MATCH` over Rust-analyzed terms joined with **OR**, ranked by `bm25()`, top 50. Record a decision that supersedes the AND rule of decision 014 for this channel.
- Fuse with `evidence_core::evidence::fusion` (RRF, k = 60), take the top five, and return `Answer::Candidates` with a `query_id` bound to the workspace generation.

**Done when.** `semantic.rs` replay reaches `verify` for every query (the gate itself comes in T6). Add Criterion benches for fused queries at 1k, 10k and 100k chunks. Measure tile load time and RSS at 100k on the iOS simulator.

## T6 · R17 part 2 · Answerability gate and on-device reranker

**Goal.** `verify` per decision 021, and a host reranker on iOS and Android behind a feature flag.

**Scope.**
- `Workspace::verify(query_id, scores)` applies `GateConfig` (`Score` or `Margin`) to the candidates of that query. It returns `Supported { reason: Verified }` with the top citation, or `InsufficientEvidence`. A stale `query_id` (workspace switched or written since) returns `Closed`.
- Without a configured gate, semantic answers stay `Candidates` and never become `Supported`.
- **Breaking:** keyword `search` must stop reporting unverified matches as `supported`. `Workspace::query` in `evidence-ffi/src/search.rs` currently wraps every AND keyword match in `Answer::Supported`, which contradicts goal 3 of the design. Return `Candidates` with a real `query_id`, so the same `verify` call accepts them. This includes searches that pass `code` as a filter, because a filter is not an exact lookup. Keep the AND matching, the order, the `limit` of up to 25 and the citations unchanged.
- After this change only two paths produce `supported`: an unambiguous exact code match and an accepted `verify`. Check this at the FFI boundary with a test that covers `search`, filtered `search`, `hybrid` and `lookupCode`.
- Update the consumers: `example/library.ts` drops the status, so pass it through and label unverified matches in the demo UI. Update the on-device probes, the Swift and Kotlin smoke tests, Jest, both READMEs and CHANGELOG.md. Amend decision 030, which still keeps the old `search` behavior, or supersede it with a new decision.
- In the Expo module, add an optional reranker using ONNX Runtime on iOS and Android with `Horizon-Labs/multilingual-reranker-small` int8 at the revision pinned in `tools/semantic/answerability.mjs`. Download it at runtime into the app's cache with a checksum; never bundle it in Git.

**Enable and pass.** `tests/semantic.rs`: `compact_reranker_gate_never_supports_unanswerable_questions` and `reference_reranker_gate_never_supports_unanswerable_questions`.

**Also.** Measure reranker latency per query (five pairs), peak RSS and app size delta on the iPhone with `tools/device-bench/ios.sh` or a dedicated screen, and record them in VALIDATION.md. If the cost is unacceptable, keep the gate but document the fallback (candidates only) per decision 021.

## T7 · Device verification

**Goal.** Physical-device evidence for the finished pipeline.

**Scope.**
- Run `tools/device-bench/ios.sh` on the iPhone and `tools/device-bench/android.sh` on a physical Android phone.
- Run the fixture through the native module on both phones, including reopen and airplane mode (E04, E07).
- Record a 60-second demo: a correction, an account switch, a future-dated change and a missing source (PLAN.md demo script).

**Done when.** VALIDATION.md has physical-device rows for both platforms and PLAN.md marks E04 and E07 complete.
