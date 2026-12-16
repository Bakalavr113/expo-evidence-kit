# Design · R12 and R17 · one store with gated hybrid evidence

15 December 2026. Implements [REVIEW-ISSUES.md](REVIEW-ISSUES.md) R12 (one store) and R17 (vectors and hybrid search), taking R13 (typed FFI) and R14 (code patterns) into account. The design is based on these measurements:

- E05 and E06: SQLite wins on cold open, write cost and durability.
- [sqlite-vec comparison](VALIDATION.md#exact-vector-search-with-sqlite-vec--15-december-2026): Rust scores vectors 6.8 times faster.
- [Semantic acceptance](VALIDATION.md#semantic-acceptance--15-december-2026): keyword AND search finds 4 of 48 questions, vectors find 37.
- [Answerability gate](VALIDATION.md#answerability-gate--15-december-2026): raw similarity cannot detect missing evidence, but a cross-encoder can.
- [Decisions 019–021](DECISIONS.md).

## Goals

1. Use one implementation of the revision rules, on SQLite. Remove the JSON session, its memory budget and the JS→Rust row shuttle.
2. Keep the guarantees structural: filter by workspace, revision and deletion before any ranking. A model can never widen what is eligible.
3. Return `supported` only when evidence passes an exact code match or the answerability gate. Otherwise return candidates or `insufficient_evidence`.
4. Keep models replaceable: the embedding model and the reranker are host choices recorded per workspace.
5. Keep bulk data native. JS sends text and receives a handful of citations.

Out of scope: approximate indexes, quantization (R07), sync, OCR and generation.

## Crates

| Crate | Owns | Depends on |
|---|---|---|
| `evidence-core` | Vector math, packed exact scan, lexical analysis, fusion, citation validation, gate decision. Pure and borrowed-input. | `unicode-normalization` |
| `evidence-store` (new) | SQLite schema, migrations, transactions, workspace lock, in-memory vector tiles synced to commits. | `evidence-core`, `rusqlite` with `bundled` and FTS5 |
| `evidence-ffi` | Typed UniFFI objects, records and errors (R13). No logic. | `evidence-store`, `uniffi` |

The `Snapshot` type stays in the core as the read-only ranking view. `evidence-store` builds its inputs from rows. The `store.rs` tile layout moves behind a `VectorIndex` keyed by chunk row ID.

## Storage layout

One database file per authorized workspace: `<root>/evidence-v2/<hex(workspace)>.sqlite`. The file name encodes UTF-8 bytes as hex, as today. WAL mode, `synchronous=FULL` for commits that must survive power loss, `foreign_keys=ON`.

```sql
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
-- schema_version, embedding_model, embedding_dimension, reranker_model,
-- gate_kind ('score'|'margin'), gate_threshold, code_pattern

CREATE TABLE revisions (
  document       TEXT NOT NULL,
  revision       INTEGER NOT NULL CHECK (revision >= 0),
  effective_from TEXT,               -- ISO date; NULL means effective on write
  hash           TEXT,               -- NULL marks a deletion
  PRIMARY KEY (document, revision)
) STRICT;

CREATE TABLE chunks (
  rowid     INTEGER PRIMARY KEY,
  document  TEXT NOT NULL,
  revision  INTEGER NOT NULL,
  ordinal   INTEGER NOT NULL,
  anchor    TEXT NOT NULL,
  start     INTEGER NOT NULL,    -- UTF-8 byte range in the anchored section
  end       INTEGER NOT NULL CHECK (end > start),
  quote     TEXT NOT NULL,       -- exact bytes [start, end) of the section
  terms     TEXT NOT NULL,       -- Rust analyzer output, space separated
  vector    BLOB,                -- little-endian f32 × embedding_dimension, unit length
  UNIQUE (document, revision, ordinal),
  FOREIGN KEY (document, revision) REFERENCES revisions ON DELETE CASCADE
) STRICT;

CREATE TABLE codes (
  code      TEXT NOT NULL,       -- byte-exact, never normalized
  document  TEXT NOT NULL,
  revision  INTEGER NOT NULL,
  PRIMARY KEY (code, document, revision),
  FOREIGN KEY (document, revision) REFERENCES revisions ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE INDEX codes_by_revision ON codes(document, revision);

CREATE VIRTUAL TABLE chunk_terms USING fts5(
  terms, content='chunks', content_rowid='rowid',
  tokenize="unicode61 remove_diacritics 0 categories 'L* N* Co Mn Mc'"
);
-- AFTER INSERT and AFTER DELETE triggers on chunks keep chunk_terms in sync.
```

The rules this layout encodes:

- **Eligibility is a date-scoped join.** On date `D`, a document's eligible revision is its highest revision with `effective_from IS NULL OR effective_from <= D`. If that revision is a deletion, nothing is eligible. Queries without a date treat every dated revision as ineligible, so a future rule can never leak in. The host supplies dates and the store never reads the clock, which keeps results deterministic. Every ranking step starts from this join, so no model can widen it.
- **Future revisions are stored, unreachable text is deleted.** A write may add a revision that takes effect later while the current one stays eligible. Chunks that no date can reach are deleted in the write that hides them. `compact(as_of)` deletes the revisions, chunks and codes that cannot be eligible on or after `as_of`, and earlier dates are refused afterwards. See decision 028.
- **Rust owns text analysis.** `terms` stores the output of the core analyzer: NFKC, lowercase, optional language folding. FTS5 only splits that output on spaces. Keyword behaviour stays identical across platforms and independent of the SQLite build.
- **Vectors live with their chunk.** A vector is written in the same transaction as its revision, so a crash can never pair a vector with the wrong text.
- **Store sections, not just chunks?** Keep only chunk quotes. A citation needs the quote, anchor and byte range, and the host still owns the full source document for its viewer.

## Write path

`apply(batch: Vec<Change>) -> Result<Vec<Applied>, StoreError>` with `Change = Upsert { id, revision, hash, sections, chunks, codes } | Remove { id, revision }`. At most 100 changes per batch.

1. Validate everything before opening a transaction:
   - IDs, anchors and byte ranges on char boundaries;
   - the quote equals the section slice;
   - codes match the workspace `code_pattern` (R14);
   - vectors are finite, of the workspace dimension and nonzero (`UnitVector::new`).
2. In one `IMMEDIATE` transaction, for each change, read the document's highest stored revision and the hash of the same revision if it exists:
   - lower than the highest stored revision → `Stale`, and the whole batch rolls back;
   - an equal revision with an equal hash and date → no-op; anything else → `Conflict`, rollback;
   - a lower revision scheduled for a later date than this change → `ScheduledConflict`, rollback, unless the caller sets `supersede_scheduled`;
   - otherwise insert the revision, its chunks and its codes. Earlier revision numbers, hashes and codes stay until `compact`.
3. Commit, then apply the same changes to the in-memory `VectorIndex`. If the process dies between the commit and this step, the next open rebuilds the index from the database.

Batch errors name the failing change index, so the host can retry the rest.

## Code pattern changes

`Workspace::change_code_pattern(new_pattern)` is an explicit exception to the usual configuration mismatch rule. Open with the stored configuration first. Under the workspace lock, atomically delete only nonmatching code postings from all revisions and update the pattern in metadata. Return the deleted posting count and publish the new live pattern after commit. Failure preserves both the previous pattern and its codes. A later open requires the new configuration. See decision 026.

## Vector index

On open, load `rowid, document, revision, vector` for chunks with vectors into the packed eight-row tiles from `store.rs`. Key them by chunk `rowid` and keep a reverse map for deletes. Tiles may hold chunks of several revisions of one document. The scan filters rows by the eligible (document, revision) set for the query date before scoring, the same way required codes filter documents.

Loading happens on a background task:
- keyword and code queries work immediately;
- semantic queries wait for the load, or return `Busy` if the host passes `wait: false`.

Measure the load at 10k, 100k and 250k chunks on phones. 250k × 384 × 4 bytes is 384 MB, which is beyond the phone budget. Record the result and treat R07 (int8 tiles, or memory-mapped tiles with an exact rescore) as the follow-up if cold load or memory fails the budget.

## Query path

`query(Query { text, vector: Option<Vec<f32>>, codes: Vec<String>, limit, as_of: Option<date> })` returns `Answer`.

1. **Scope.** The workspace is the open database. Eligible chunks are those of each document's eligible revision on `as_of`, as defined above. Required `codes` restrict the documents through the `codes` table before any scoring.
2. **Exact code lookup.** If the query text contains exactly one token that matches `code_pattern` and it resolves to exactly one active document, return that document's chunks as `Supported { reason: ExactCode }`. Ambiguity returns no exact result, as `lookupInvoice` does today.
3. **Keyword channel.** Use FTS5 `MATCH` over the analyzed query terms joined with **OR** (not AND), ranked by `bm25()`, top 50. The semantic fixture showed that AND matches almost no natural questions. Record this change from decision 014 as a new decision.
4. **Semantic channel.** If `vector` is present, run the exact tile scan over eligible chunks, top 50.
5. **Fusion.** Apply reciprocal rank fusion (`fusion.rs`, k = 60) and keep the top 5 as candidates, each with its quote, anchor, range, revision and per-channel ranks.
6. **Answerability gate.** See the next section.

`Answer = Supported { reason, citations } | Candidates { citations } | InsufficientEvidence { trace }`. `Candidates` means "related text exists but was not verified"; the UI must not present it as an answer. `trace` lists counts of excluded deleted or superseded documents for the "no current source" explanation. It never includes their content.

## Answerability gate

The core defines the decision. The host runs the model.

```rust
pub struct GateConfig { pub kind: GateKind /* Score | Margin */, pub threshold: f32, pub reranker: String }
pub fn decide(candidates: &[Candidate], scores: &[f32], gate: &GateConfig) -> Answer;
```

The FFI exposes two calls, so the reranker can run in any runtime (ONNX Runtime from Swift/Kotlin, or a later Rust `ort` backend) without a JS hop for bulk data:

1. `query(...) -> Answer`. With no gate configured, semantic results return as `Candidates`.
2. `verify(query_id, scores: Vec<f32>) -> Answer`. The host scores the five (question, quote) pairs and the core applies the stored threshold.

`query_id` binds `verify` to the candidate set returned by `query` in the same workspace generation. A workspace switch or write invalidates it and returns `Closed` or `Stale`.

The defaults come from decision 021: `multilingual-reranker-small`, score threshold calibrated on the semantic fixture. `bge-reranker-v2-m3` with a margin gate is the quality reference. Thresholds are stored in `meta` together with both model IDs. A workspace with no embedding configuration may enable one model and positive dimension together at open. A workspace without a gate may likewise enable a reranker, kind and threshold together. All other configuration must match. Once enabled, model replacement, removal and dimension changes fail with `ConfigMismatch`. Changing an existing model requires a separate migration and recalibration.

## Migration from evidence-v1

Fresh creation and migration both build a complete database in `evidence-v2/<hex>.staging` and rename the closed file into place. Remove a stale stage for this workspace only after taking its lock. An existing truncated file is corrupt and must stay untouched.

On `open`, if `evidence-v2/<hex>.sqlite` is absent and `evidence-v1/<hex>/` exists:

1. Import every JSON row in one transaction. An active row becomes one chunk covering its whole section, with no vector. A `section: null` row becomes a tombstone.
2. Write `meta.schema_version = 2`, then rename the JSON directory to `<hex>.migrated-v1`. Never delete it automatically.
3. Expose `missing_vectors(limit) -> Vec<ChunkRef>` so the host can embed the imported chunks later. Until then, those chunks take part only in keyword and code search.

If a nonempty v1 code does not match the configured pattern, retain the text without the code and persist the number of such rows in `meta.migration_skipped_codes`. A corrupt row aborts the migration with `Corrupt`. The source stays intact and no v2 database or SQLite sidecars remain.

`set_vectors(&[VectorUpdate])` fills existing chunks by document, revision, anchor and UTF-8 byte range. Validate the entire batch before one write transaction. Unknown or ambiguous addresses fail. Equal normalized bytes are idempotent and a different vector conflicts. The current undated `missing_vectors` excludes dated revisions, superseded rows and deletions.

## Concurrency and lifecycle

- One `Workspace` object per open database, holding the file lock, one write connection and one read connection (WAL allows reads during writes).
- Opening another workspace closes the previous one. A generation number invalidates old handles and query IDs.
- All calls run on the Expo `AsyncFunction` queue, never on the UI thread.
- Cancellation stays cooperative. Long scans check an atomic flag between tiles.

## App size

`rusqlite` with `bundled` compiles SQLite into the library. If the app also uses `expo-sqlite`, it ships two copies. Measure the IPA and AAB delta. On iOS, evaluate linking the system SQLite instead of `bundled`, but verify that it supports FTS5 with the required options. Record the result in DECISIONS.md.

## Test-first skeleton

`rust/crates/evidence-store` holds the public API from this document and returns `StoreError::Unimplemented` everywhere. Its `tests/` directory encodes the acceptance criteria below. Each test is `#[ignore]`d with the task that enables it. See [CODEX-TASKS.md](CODEX-TASKS.md).

## Testing and acceptance

| Area | Test |
|---|---|
| Contract | `fixtures/cases.json` through `evidence-store` on the host and through the native module on simulators and a physical phone, including reopen |
| Semantic | `fixtures/semantic.json` through `query` + `verify` with scores replayed from `fixtures/semantic-scores.json`: zero leaks, zero ineligible citations, zero false support; correct answers within two of the recorded gate |
| Effective dates | A dated revision is ineligible before its date and without a date, and becomes eligible on it |
| Durability | Kill between write and commit (child process) → old or new revision only; reopen rebuilds tiles identically |
| Migration | v1 workspace with active rows and tombstones → same answers; directory renamed; corrupt row leaves state untouched |
| Concurrency | Write during query, workspace switch during query, verify after switch → `Closed` |
| Performance | Criterion: write batch, keyword, semantic, fused query at 1k/10k/100k chunks; cold open and tile load on phones |

## Work order for implementation

1. Create `evidence-store`: schema, `apply`, tombstones and the contract fixture on the host (R12, part 1).
2. Add the v1 migration and remove the JSON session path from `evidence-ffi` (R12, part 2).
3. Add the typed UniFFI API and update the Expo module and `src/search.ts` (R13).
4. Replace `INV-` with a configurable code pattern (R14).
5. Add the vector BLOBs, the tile index, the OR keyword channel and fusion (R17, part 1).
6. Add the gate configuration, `verify` and a host reranker on iOS and Android behind a feature flag (R17, part 2). Measure on phones, then choose the default model.

Each step ends with `cargo fmt`, `cargo test --workspace`, `cargo clippy -D warnings`, the acceptance suites and updates to DECISIONS, PROGRESS and CHANGELOG.
