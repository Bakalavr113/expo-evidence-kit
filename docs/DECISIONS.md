# Engineering decisions

The [architecture proposal](ARCHITECTURE.md) describes the full SDK. These decisions apply to implemented code.

## 002 · Vector mathematics · 14 December 2026

Use one safe Rust library with no runtime dependencies. Keep Criterion in development dependencies. Defer bindings, threading and storage until there is a batch workload to expose.

Borrow contiguous `&[f32]` inputs for the duration of a call. The caller retains ownership. Rust infers the lifetimes because no references escape. Only normalization allocates a new owned `Vec<f32>`. Allow any nonempty dimension. Check lengths before zip since zip silently stops at the shorter input.

Widen before multiplying and return scalar results as `f64`. This protects the range of finite float32 products, including subnormals, at a potential throughput cost. Ordinary summation still loses precision under cancellation. Clamp cosine to its mathematical bounds for roundoff. Cosine reuses the checked dot product three times for clarity. For repeated comparisons, normalize once and benchmark dot products.

Return `Result<T, VectorError>` for recoverable failures. Reject nonfinite components and report their zero-based index. Zero vectors have length zero and a valid dot product. Reject them for normalization, cosine and future embedding ingestion. Display and Error traits support human-readable diagnostics while callers can match enum variants directly.

## 003 · In-memory exact retrieval · 14 December 2026

Each VectorStore belongs to one workspace and one fixed embedding dimension. The host selects the store and must keep model fingerprints separate. DocumentId identifies the single embedding for that document. A BTreeMap keeps IDs ordered, so equal scores retain ascending ID order. Each record contains either the current normalized vector and caller-supplied content hash or a tombstone. Matching retries skip validation and writes. Invalid new vectors fail before replacement. This synchronous API has no staging or recovery across restarts.

Normalize once per write and query. Scan all active records and keep a sorted Vec of up to K borrowed hits. Binary insertion is simple for K=5 and avoids sorting the corpus. With N records and D dimensions, worst-case time is O(N × (D + K)) because insertion can shift K elements. Scratch space is O(D + K). Reconsider a heap if large limits become common.

Hits borrow IDs from the store. Rust prevents mutation through &mut self while those references are still in use. A future native adapter must copy compact results across the boundary and recheck workspace epoch and revision before display.

## 004 · Evidence snapshots and ranking

Keep the mutable single-vector store as a baseline. Build an independent Snapshot from one authorized workspace and one active revision per document. The host omits deleted or pending sources and replaces the snapshot on revision or workspace changes. This avoids reading a changing index during ranking. The caller must recheck freshness before presenting results.

Each chunk owns a normalized vector and borrows its original anchor and quote. Offsets are half-open UTF-8 byte ranges within a section. Rust str::get rejects invalid boundaries. Only the snapshot supplies citation text. External candidates supply identifiers and a finite score where larger is better.

Rank matching candidates by descending score, ascending document ID and ascending chunk ID. Keep the highest-ranked passage when ranges intersect in the same document and anchor. Adjacent ranges remain eligible. Apply the limit after suppression so duplicates cannot exhaust the result budget. For M eligible candidates, sorting costs O(M log M) and overlap checks cost up to O(MK). Scratch storage grows with M. Benchmark before optimizing this correctness baseline.

InsufficientEvidence means no eligible passage. Supported indicates available passages only. Semantic relevance thresholds and answer verification remain separate work.

## 005 · Reciprocal Rank Fusion and exact identifiers

Snapshot::fuse accepts two external candidate pools. Snapshot::hybrid_search accepts external keyword scores and computes semantic scores from the query vector. Higher scores must indicate better matches within each pool. The adapter must invert lower-is-better scores before calling either method. Use full candidate pools where possible because discarded hits cannot be recovered.

The host extracts and canonicalizes identifiers using the same rules for ingestion and queries. Attach trusted codes to active documents via add_document_with_codes. Every supplied query code must match the same document exactly, including leading zeros. An empty slice disables this filter. Missing codes yield insufficient evidence even when vector matches exist. Plain rank and search are unfiltered by code.

Filter before assigning one-based positions. Sort by score and stable IDs, count each chunk once per channel and sum 1/(60 + rank) over present channels. Apply overlap suppression and limit after fusion. Citation.fusion exposes both ranks and FusionTrace::score reconstructs the score. This measures agreement across lists, not confidence. The full vector scan votes even for weak matches. Relevance thresholds still need calibration. Candidate storage grows linearly with the size of both input pools.

## 006 · E01 adapter comparison

Keep the asynchronous comparison interface in tools/acceptance independent of the eventual public Expo SDK. An Open factory binds each handle to one workspace. The runner closes the previous handle when switching accounts or reopening. It reads the canonical fixture directly to avoid duplicate expectations. A discriminated result carries workspace and status, plus document ID, revision and verbatim quote when supported.

The Node desktop reference uses a separate SQLite file per workspace and a single writer. Null code and quote retain the deletion revision. Only one distinct explicit INV code is supported. Synchronous database calls are confined to this desktop test implementation.

## 007 · Expo module boundary

Keep the playground in the standalone module's example directory. Its file dependency exercises Expo autolinking against the local package. Generate app-specific native projects with prebuild and track the reusable Swift and Kotlin module sources. Keep npm publication disabled.

The asynchronous probe checks text and platform transport independently of retrieval. The next adapter should convert snapshot-borrowed Rust citations into owned compact results before handing them to UniFFI. Keep bulk embeddings native.

## 008 · UniFFI boundary

The evidence-ffi crate owns the exported API. Its Rust library supports tests, the static archive targets Swift, and the dynamic library supports Kotlin through JNA. The bindgen feature enables the CLI only for generation. The runtime and generator share one exact UniFFI 0.29.4 dependency. Generate from host library metadata under rust/target/bindings. Keep generated sources and binaries out of Git and regenerate together when changing exports.

The diagnostic takes owned Vec<f32> arguments because buffers must survive conversion across the language boundary. The core borrows those allocations for the calculation. Map every VectorError explicitly to SimilarityError with u64 fields so platform pointer widths never change the exported type. UniFFI generates the low-level memory and calling conventions. Keep this synchronous function off the UI thread in the future Expo wrapper. Production ranking should exchange compact records instead of repeated vector copies.

## 009 · Mobile Rust linking

Use Expo Modules API AsyncFunction and requireNativeModule. No custom React Native TurboModule spec or Codegen configuration is needed for these calls. The generated UniFFI sources handle the Swift/Kotlin to Rust boundary. CocoaPods links an XCFramework of static Rust libraries and exposes the C header through the pod umbrella. Gradle consumes generated Kotlin and per-ABI shared libraries with JNA 5.17.0.

Each platform converts JS numbers to Float before UniFFI serialization. Reject vector failures with stable codes ERR_EMPTY_VECTOR, ERR_DIMENSION_MISMATCH, ERR_NON_FINITE and ERR_ZERO_MAGNITUDE. This diagnostic copies vectors, so keep the corpus native when adding ranking.

## 010 · Memory-bounded mobile comparison

A UniFFI BenchmarkBatch object owns one synthetic VectorStore. Kotlin closes it with use and Swift releases it through ARC. JS keeps one reference batch at a time. The raw vectors occupy 1.536 MB per batch before allocator and index overhead. No vector array crosses the bridge during this workload.

Each engine returns only its five best rows per query per batch. A row outside its local top five already has at least five rows ahead of it globally under the same score and document-ID ordering. Keeping just those local winners therefore preserves exact results. The JS coordinator merges batches, verifies parity and supports cancellation at batch boundaries.

## 011 · Preserve exact scores while reducing scan cost

Make the normalized vector an internal type with a private field. Check finiteness and length during construction. Score eight independent rows together in safe Rust, sharing the query component while retaining the original f64 addition order for each result. A partial batch uses the checked scalar routine. Metadata travels with borrowed rows, so no embedding moves or copies at query time beyond the normalized query itself. An ordered store can reject a tie with the last retained result because it visits smaller IDs first. A future change to traversal order must preserve that tie rule explicitly.

For citations, partition the highest 2 × limit results using the full deterministic order. Sort this prefix first and sort the remainder only if overlap suppression exhausts it. This saves sorting work for small limits but still materializes all candidates. Hybrid search still sorts the full semantic list to assign exact ranks. The local scan is unique and exhaustive after filtering, so only keyword ranks need a map. External fusion keeps its general duplicate handling for both lists.

Keep the exact implementation as a reference. Before considering approximate search or quantization, profile resident memory, recall and full response time on physical devices. Prefer an indexed exact lookup when the request contains a unique structured identifier.

## 012 · Separate mobile scan timing from elapsed time

The coordinator measures one full engine stage in addition to the per-query scan median. A frame listener tracks JS gaps. Wait for a frame when a nominal 60 Hz frame interval has elapsed since the previous callback and at the end of the stage to observe the last gap. A fast batch can share a frame with other batches. An abort wakes the waiter even when the app is backgrounded and frame callbacks stop. Cancellation still lets an in-flight batch finish.

Ship Android consumer shrinker rules with the library so generated Expo projects inherit them. JNA dispatch and UniFFI rely on named symbols, reflected fields and runtime annotations. Preserve JNA and the generated native interfaces and structures, and scope missing desktop-class warnings to the four AWT types referenced by JNA. Keep R8 enabled.

## 013 · Native search lifecycle and packed vector storage

The Expo module owns a UniFFI SearchSession. A mutex serializes access, and opening another account replaces the active workspace. A generation number invalidates old handles. A JavaScript queue checks the generation and abort signal before dispatch and after a reply. This prevents delivery of stale results. A dispatched write may still commit. Closing the workspace releases the file lock and all postings.

The first persistent API uses a single anchored section per document. Validate before staging a write, sync the staged file and rename it before replacing in-memory postings. File names encode UTF-8 bytes as hex. The per-document JSON layout keeps this experiment small. Rebuilding the index on open, incomplete power-loss durability and missing persisted vectors remain tracked in R05.

The separate vector store interleaves eight rows per tile in a contiguous allocation. Compiled arm64 code used fcvtl, fmul.2d and fadd.2d in the scoring loop. Preserve scalar f64 accumulation order per lane. Fill deleted slots with the last live row, update its reverse mapping and shrink sparsely populated buffers. Score ties compare document IDs explicitly because storage order changes.

## 014 · BM25 after exact filters

R01 keeps AND semantics, counts word occurrences and section lengths, and uses BM25 with k1 = 1.2 and b = 0.75. Statistics are local to the active workspace. The optional code filter contributes zero to the score. The free-text field can also match tokens from a document's code. Query terms are unique, equal scores use ascending IDs, and a code-only lookup needs no scoring. Start with the smallest posting list. Keep only the best requested hits while evaluating all candidates.

## 015 · System glass for navigation and controls

Use Expo GlassView for the search field, account control, size selector and floating navigation when both availability checks pass. Use contrasting translucent surfaces elsewhere. Keep the document cards readable without a blur per result. Account for the device insets and reserve scrolling space behind the dock.

## 016 · Unicode search and workspace memory

Apply unicode-normalization NFKC then lowercase to the free text on ingestion and lookup. This handles equivalent encodings with a maintained Unicode implementation. Keep the original text for quotations. The index takes an optional function for token analysis. The Ukrainian option folds a small list of day inflections to день to avoid broad suffix collisions. Exact code metadata is stored and matched byte for byte. Free-text searches also have a separate ASCII-lowercase alias for discoverability. Use the explicit code parameter for mandatory equality.

Share each document identifier across postings and lengths with Arc<str>. Clones share an immutable allocation across threads. Removing the last strong reference releases the ID. The allocator may retain pages for reuse.

The prototype defaults to 67,108,864 weighted units per workspace. Charge 512 per row plus twice the ID bytes. For active sections add 512, twice the text and code bytes and the anchor length. Charge 96 per indexed occurrence and 512 per distinct vocabulary entry. This heuristic accounts for sparsity, B-tree overhead and deletion records. It is an admission policy, not a byte-accurate RSS ceiling. Reject projected overflow before committing or admitting a restored row. A failed open drops the partial index. Serialization, OS caches, Hermes and native allocations consume additional memory. Limit pending JS submissions to 32 and always allow close. Prefer a disk-backed index over raising this budget for large collections.

## 017 · Invoice lookup and the storage comparison

A ranked keyword hit can mention an unrelated invoice. Resolve an invoice against exact active metadata before limiting results. Keep this operation separate from general BM25 search. The Rust index lends the session a document ID with Option<&str>. The session copies the citation into the response before control returns to JavaScript. The caller cannot retain a reference into a changing index.

Keep E05 in a separate workspace database owned by Expo SQLite. Replay the same fixture against each adapter independently. Avoid dual writes or migration of existing JSON data during the comparison. Measure restart costs and memory before selecting a permanent backend. Plan recovery for existing workspaces that exceed the current admission budget before migrating data.

## 018 · E05 reference adapter

Use one Expo SQLite connection at a time, one hex-encoded UTF-8 filename per authorized workspace and a serialized queue. Invalidate old handles when a switch is accepted and discard late replies. Closing remains possible when the queue is full. Limit the queue to 32 operations and outstanding write strings to 2,097,152 UTF-16 code units. This bounds retained inputs. It cannot cap process RSS.

Keep the reference contract at one current invoice per document. A stable integer rowid links the document to an external-content FTS5 index. Bound parameters and literal phrases keep user text out of FTS operators. Resolve invoice codes separately by binary equality, fetching at most two rows to detect ambiguity. Use a single UPSERT statement for up to 100 rows. Triggers ignore identical retries, abort the statement on stale or conflicting revisions and update the token index atomically. Deletion retains only ID and revision. A newer revision can restore it.

SQLite avoids rebuilding all in-memory postings on reopen. Its FTS5 phrase semantics differ from the Rust analyzer and its invoice records lack general section anchors. Keep the two implementations isolated until the E06 comparison and a migration design address these differences.

## 019 · Use the simplest path that meets the evidence contract

The [E06 trials](E06.md) show that indexed SQLite already passes the invoice fixture. The Rust hot index reduced median latency for a ubiquitous term by about 22 ms at 100k documents on the host. Maintaining a second full corpus in RAM for exact codes alone would save only microseconds per lookup here. Prioritize a durable SQLite candidate source and evaluate Rust on bounded candidates for ranking and validation. Compare recall against full ranking before limiting candidates in production. Keep the mobile store unchanged pending migration tests.

## 020 · Do not infer "no current source" from raw cosine similarity

The first semantic run found no cosine threshold that separated answerable from unanswerable questions with multilingual-e5-small. A deleted source's question scored higher (0.818) than several correct answers. Semantic results must pass an explicit answerability check before the app shows them as supported. Candidates are a cross-encoder reranker, a margin against the next result, agreement with the keyword channel, or a generation step that must quote the passage. Measure false support and false abstention for each on the semantic fixture. Until then, the native API keeps semantic hits out of the supported status. Workspace and revision filtering stay structural and unaffected.

## 021 · Gate semantic evidence with a cross-encoder

On the held-out split, two multilingual cross-encoders gave no false support and no wrong citation over the top five cosine candidates: bge-reranker-v2-m3 with a top-1 minus top-2 margin (23 of 26 answered, int8 about 571 MB, 85 ms per query on the host) and the mmBERT-based multilingual-reranker-small with a score threshold (20 of 26, about 268 MB, 46 ms). Cosine gates could not reach zero false support without discarding almost every correct answer.

Adopt a cross-encoder gate for semantic queries, applied after workspace and revision filtering, so isolation and revision rules stay structural. Start the mobile work with multilingual-reranker-small and keep bge-reranker-v2-m3 as the quality reference. Keep the reranker replaceable like the embedding provider, store both model IDs and the calibrated threshold with each workspace, and recalibrate whenever either model changes. Measure latency, memory and app size on the lowest supported phones before shipping. If on-device cost is too high, return candidates without the supported status rather than weakening the gate.

## 022 · Eligibility depends on the date as well as the revision

Policies often change on a known future date. The newest stored revision is then not yet the rule in force, and citing it is as wrong as citing a superseded one. A revision may carry `effective_from`. On a given date the eligible revision is the highest one already in effect, and a deletion can also take effect later. The host passes the date with each query. The store never reads the clock, so replays and tests stay deterministic, and a query without a date never treats a dated revision as eligible. The semantic fixture gained a future payment revision and a future deletion. Every mode passed with no early citation. The store design keeps future revisions next to current ones and compacts revisions that can no longer become eligible.


## 023 · SQLite workspace ownership and exact lookup traces

Hold an exclusive standard-library lock on a sibling file until both SQLite connections close. This keeps ownership separate from SQLite's own database locking. Use bundled SQLite for consistent FTS5 availability until app integration makes a size comparison possible.

Resolve one distinct literal as in the existing invoice lookup. Repeated mentions of the same code are harmless. Count each matching historical document once when its effective revision is deleted or no longer carries the code. Future-only matches do not contribute. Required codes must coexist on the same eligible revision. Validate vectors and retain normalized bytes atomically so accepting a chunk never discards the embedding. Tile loading and scoring remain T5.

The original crash test launches its child with `--ignored`, which filters out the writer after enabling the test. Preserve the acceptance body and cover this gap with a separate test that requires a first commit before SIGKILL. This also distinguishes a recovered commit from an empty workspace.

## 024 · Migrate one workspace at a time and retain the original

The v2 sidecar lock serializes opens. If present, the v1 writer lock must also be available. Stream JSON files into one transaction in a temporary directory on the same filesystem. A rollback journal keeps the staged database self-contained. Close it before publishing by rename, reopen in WAL mode and archive the v1 directory only after both connections succeed. Staging requires enough disk for both layouts. The first open can be slow and runs on the native queue.

A migration count in meta also marks a committed import. If the process stops between publication and the archive rename, the next open finishes the rename without importing twice. Never replace an existing archive. A failed import keeps the source and removes SQLite files created for the attempt. The lock file can remain. Fresh databases use the same staged creation path so an interrupted first open cannot publish an empty file. On each open remove only this workspace’s stale `<hex>.staging` directory under the lock. Open the final path without SQLite's create flag and reject existing truncated headers as corrupt.

The v1 adapter validates file names, sizes and required row fields, including an explicit null for tombstones. A nonmatching code is the one recoverable field. Preserve the section, omit the code and report a count. SHA-256 over the serialized section gives migration and subsequent JSON writes the same content identity. The optional JSON migration operation returns the persisted count without changing existing replies.

## 025 · Fill vectors separately and keep the JSON search contract

A host can attach an embedding after an upsert with no revision change. Resolve document, revision, anchor and byte range under the exclusive workspace lock, reject ambiguous addresses, and compare normalized little-endian bytes. Retry of equal bytes succeeds. A missing address, invalid vector or conflicting value rejects the entire batch. The conditional SQLite update also guards against overwriting a populated column. The current backfill queue has no date argument and uses the undated eligibility rule. A model-free workspace may add its first model and dimension in a single transaction if every other setting matches. Changing or dropping either later would invalidate stored embeddings and is rejected.

The existing search operation keeps AND keyword semantics with FTS5 ranking over matched rows and exact metadata filters. The separate invoice operation uses the store's literal lookup. Hybrid OR retrieval remains T5. The example uses native search directly. It reads the four known demo IDs for seeding and displaying the unfiltered library. PO and OPS labels are document IDs until configurable native patterns land. The standalone host-ranking API remains compatible. The previous memory admission estimate no longer applies.

A first E05 run showed lookup time growing with the corpus. SQLite's query plan for the reverse join from a citation to its codes built an automatic partial covering index. Add a persistent index on (document, revision) at open, including on T1 databases. This trades an additional index write per code for bounded retrieval of citation metadata.

The approved durability fix supersedes the test workaround in decision 023. The child now runs with --include-ignored and the parent requires a recovered commit across the 20 rounds. Keep the two-document recovery test for batch atomicity.

## 026 · Change exact code patterns explicitly

Keep one literal ASCII prefix and one nonempty digit or alphanumeric body per workspace. The Rust store uses one matcher for writes, migration and query tokens. The native open request supplies the historical invoice default when the JS caller omits a pattern. The old invoice operation remains a compatibility alias. The demo accepts mixed-case prefix input but leaves body bytes unchanged. The native API remains byte-exact.

Opening with a different pattern still fails. A host must open with the stored pattern and call `changeCodePattern` deliberately. In Rust, `&mut self` grants exclusive access to this handle during the change. The workspace lock excludes another owner. An IMMEDIATE transaction reads distinct codes in pages of 256, deletes incompatible postings across all revisions, and updates metadata. Paging bounds the number of codes held in memory. The scan still takes time proportional to the stored codes. The in-memory pattern changes only after commit.

The result counts deleted postings, so one code can count multiple times. Documents, chunks, embeddings, hashes and tombstones stay intact. Switching back cannot reconstruct discarded metadata. A host must supply such codes at a higher revision. The separate Purchasing demo avoids migrating existing Hotel or Restaurant data.

## 027 · Typed workspace and bounded transactions

The Expo module owns the storage root and one generated UniFFI workspace. A Rust mutex serializes access and shutdown releases the database lock. Account generations prevent late results from crossing workspace switches. The Rust answer enum works like a TypeScript discriminated union. Only the candidates variant carries a verification ID. The existing one-section API keeps its AND keyword semantics during the transition to T5. Verification forwards the store result, including UNIMPLEMENTED until T6.

Batching amortizes bridge and durable commit costs. A call rejects more than 100 changes so callers know the entire batch commits or rolls back. The store reports validation positions separately from messages. Single writes use a one-element batch. SQLite selects the latest eligible revision before ranking and reads citation metadata at the same date. The legacy row conversion preserves existing content hashes. The FFI crate uses serde_json only in tests to read synthetic fixtures and construct v1 imports.

## 028 · Unreachable text is deleted, scheduled changes are protected

An undated revision is eligible on every date, so it hides every lower revision. A dated one hides lower revisions that start on the same day or later. The write that hides a chunk now deletes it. Dated queries stay complete because only text that no date could return is removed. BM25 statistics then depend on reachable text alone. Scheduled text still counts before its date.

The same rule exposed a defect. Correcting today's text with an undated revision silently cancelled a change scheduled for next year. Such a write now fails with `ScheduledConflict` and the index of the change. The host can date the correction, resend the scheduled change with a higher revision, or cancel it with `supersede_scheduled`. The flag belongs to the call and not to a document, so it stays visible where the decision is made. The store does not know today's date. Once a dated rule is in force, date the next write as well, or call `compact` with the current date.

`compact(as_of)` erases the revisions, codes, hashes and text that cannot be in force on or after the date. It keeps the deletion marker, so stale writes still fail, but refusals no longer count what was erased. The date is stored, and queries for earlier dates fail with `HistoryCompacted` instead of returning a partial answer. A query without a date finds nothing for a document whose rule in force is dated.

Deleting a row does not erase it. SQLite `secure_delete` overwrites freed pages, the FTS5 `secure-delete` option removes terms from the index, and `compact` truncates the write-ahead log. Tests search the raw files for the deleted text. Until `compact` or `close`, the log can still contain it. Flash storage, filesystem snapshots and backups are outside the store's control. The cost is slower replacement, see [VALIDATION.md](VALIDATION.md#store-hardening).

Schema version 3 rebuilds the keyword index from the stored quotes in one transaction on first open. FTS5 split words at combining marks, so दिन matched दान. Marks now belong to words. U+02BC is a letter in Unicode, so обʼєкт did not match об'єкт. Text analysis now splits at all three apostrophes, which keeps `supplier` matching `supplier's`. Codes are unaffected.

## 029 · Remove unused public API before the first release

`rankEvidence` ranked rows sent from JavaScript. No app code has used it since native search moved to SQLite, and it let a caller decide which rows were active. `lookupInvoice` duplicated `lookupCode`. Both are removed. Ranking and fusion stay in the core for T5. The in-memory `LexicalIndex` moved to test support, where it serves as an independent reference for the SQLite index.

## 030 · Hybrid retrieval uses OR and returns unverified candidates

Supersede decision 014 for the hybrid channel. Natural questions often share only some terms with their source. Quote Rust-analyzed terms individually, join with OR and rank by FTS5 BM25, breaking ties by document then ordinal. Preserve the AND matching of the existing mobile search and the literal code refusals. Decision 033 changes the status that search reports. Fuse up to 50 eligible hits per channel with the same generic reciprocal rank function (k = 60) used by snapshot fusion. It accepts ordered keys, counts each key once per channel and uses key order for tied scores. Decision 032 defines those keys.

Use one SQLite eligibility predicate for both channels, as described in decision 032. Resolve eligible chunk row IDs before the scan instead of copying document strings and revisions into tiles. Temporary triggers collect changed vector row IDs transactionally, including cascades. The loader reads 128 rows per page, releasing its SQLite snapshot between pages. Close and checkpoint synchronize with only a page read. The loader packs vectors outside that lock. During loading, writers keep the last committed value or deletion per changed row ID. Replay these changes before the first scan so stale pages and reused IDs cannot undo a write. This costs temporary memory proportional to changed rows. A reverse map supports swap removal. Query IDs combine a workspace generation with a sequence within JavaScript's safe integer range. Writes and reopen advance the generation. Verification rejects stale IDs as closed. A valid ID still returns Unimplemented until the T6 gate can check scores. The original FFI test used the invented ID 1 to exercise the placeholder. It now expects Closed and the fixture replay checks Unimplemented for issued IDs.

Keep the corpus native. The host can supply up to 100 backfill updates at a time through the bridge. No model or inference dependency ships here.


## 031 · Wait outside the app queue

One Expo hybrid call makes one nonblocking attempt. When a vector query encounters a cold index, the default JS caller releases its queue slot and retries after 16 ms. Each retry rechecks cancellation and the workspace handle. With `wait: false`, the first Busy reaches the caller. Direct UniFFI callers that opt to wait release the Rust mutex between attempts. This costs additional calls during loading but allows keyword and literal code requests to finish in the meantime. Literal lookup has its own store entry point and can never fall through to candidate ranking.

## 032 · One cached scope orders and filters both channels

A review found that equal fused scores followed chunk row IDs, so two phones with the same documents could show a different first result. Such ties are common: the best keyword hit and the best semantic hit score the same when neither appears in the other channel. Eligible chunks are now read once in document, revision and chunk order. Their position breaks every tie, including at the cutoff of fifty. Insertion order has no effect.

The same list filters both channels before the cutoff. It is kept for the latest date and code filter until the next write, so repeated questions skip the SQL pass. The first question after a write pays for it, about 60 ms at 100,000 chunks on the host. Keyword-only hybrid queries also pay this cost, where a rare word previously took about 4 ms. In return there is one definition of eligibility and one code path. The semantic scan reuses the tile kernel of the core.

Text that only resembles a code is searchable. A query is refused when it names several codes, or when a token starts with the prefix in any case and has no body or one with digits, such as `inv-418`. The earlier rule also refused ПДВ-20 and Expo-2026. A lookalike prefix in another script can now return unverified candidates, never a supported citation.

## 033 · Only an exact code or an accepted gate is supported

Keyword `search` used to report every match as `supported`. Containing the words of a question is not an answer to it, so it now returns `candidates` with a query ID, as hybrid search does. A `code` filter does not change that. Two paths remain: one unambiguous exact code, or scores that pass the workspace gate. This breaks the API before the first release, when it costs least.

`verify` works on the candidates the store issued, never on text from the caller. The store remembers the row IDs of the last 32 queries and forgets them on every write. It cites only the top candidate. A margin gate needs two candidates, so a lone one is refused. Scores that are missing, extra or not finite are an error and never a decision. Without a gate, candidates stay candidates whatever the scores are.

A workspace can enable a gate once, like embeddings. Reranker, kind and threshold are then fixed together, because a threshold has no meaning for another model.

## 034 · The reranker is optional and the tokenizer is shared

The model runs in the official ONNX Runtime 1.30.0 on both platforms, the version that calibrated the gate on the desktop. It stays outside the Rust core and behind a config plugin, because it adds to the app size and most apps may not need it. The module scores on its own queue, so a slow model does not hold up the store.

Token IDs come from one small Rust implementation instead of separate Swift and Kotlin ones. The Hugging Face `tokenizers` crate would add many dependencies for one layout. The parser refuses any other layout. All 287 recorded texts match the reference library. One difference is deliberate: markers such as `<eos>` inside a document stay plain text, so a source cannot end its own passage early.

The quantized model stores int8 weights but computes in floating point. Scores therefore do not depend on the other passages in the batch, and the phones reproduced the desktop scores.

## 035 · Refuse code continuations and isolate vector corruption

Reject a code immediately followed by punctuation or an invisible non-space separator and another letter or number. Refuse mixed valid and malformed identifiers. Deduplicate analyzed query terms, preserving document term frequencies.

Keep malformed vector row IDs outside the packed data. Semantic scans fail closed until the last bad row is removed or replaced. Apply committed changes without another fallible parse. A successful compaction returns its committed count even if another reader prevents WAL truncation. Such readers can delay physical cleanup until the next checkpoint or close.

## 036 · Reranker cache and lifetime

The dedicated cache belongs to one source pair. Before opening, remove retired assets and abandoned staging files. Check cached content against SHA-256, including files of the expected length. Evict the pair if construction fails. Concurrent opens of the same pair share one operation and each release their own reference. A different pair receives BUSY until the open finishes. A later open replaces the previous native session.

Android teardown marks the module closed immediately. A separate cleanup thread acquires the store and reranker monitors after any running operation. The native objects remain alive until those operations finish.

## 037 · Explicit model changes and support reasons

Opening never replaces configured models implicitly. A gate change writes all three metadata keys together, or removes all three to disable scoring. An embedding change clears all BLOBs and installs an empty live index only after the metadata transaction succeeds. A failed update leaves the original index, configuration and issued IDs usable. A repeated identical encoder request preserves completed backfill. Support reasons cross UniFFI as an enum and the public JS API as a discriminated union.

## 038 · Reserve packed rows and rebuild scope after edits

Count non-null vectors for an exact initial reservation rounded to eight rows. Concurrent writes can still grow the allocation. Reclaim spare capacity after a batch leaves a quarter or less occupied. The count adds an extra SQL pass.

Keep scope invalidation. A replacement can change row IDs, code membership, eligibility on the cached date and the ordinal positions of every subsequent chunk. Updating the dense order map incrementally would duplicate the eligibility SQL or require a new ordering representation. The measured first-query penalty remains a follow-up.

## 039 · Exercise the shipped retriever

Remove Snapshot and its private vector scan. Keep ordered reciprocal rank fusion in core. Run range validation, overlap selection and ranking regressions on persisted chunks. Suppress overlapping ranges on the same document and anchor after voting, within the two top-fifty channels. The semantic check computes eligibility independently and searches with each excluded passage's text and vector because callers cannot inject external scored candidates into SQLite.

## 040 · Separate playground diagnostics

Use a diagnostics subpath with its own type declarations. Keep the native diagnostics bridge for the playground. Consumers of the root entry point only see retrieval and reranking.

## 041 · Keep both migration paths pending owner review

No change to the v1 JSON import or the SQLite schema 2 upgrade. The [retirement options](MIGRATION-RETIREMENT.md) separate first-time import, recovery after interruption and continued access to existing archives. Each can affect a different set of users.

## 042 · No import from the unreleased v1 format

The JSON format before SQLite never left development, and the owner confirmed on 16 December 2026 that no such workspace needs to survive. The import, its archive handling and two public methods are removed. This supersedes decision 041 and decision 024, except for staged creation, which protects every new database. Files under `evidence-v1` are now ignored and never deleted. The upgrade from schema version 2 stays, because development devices hold databases with it.

## 043 · Retain verified downloads after runtime failures

This supersedes the construction-failure eviction rule in decision 036. A model load can fail under memory pressure even if its files are intact. Keep them and recheck both digests on the next open. The measured median overhead was about 110 ms on the iOS simulator and 178 ms on the Android emulator. A damaged file still requires replacement.

## 044 · A dash can join a suffix

This refines decision 035. The text between two spaces must hold nothing but the code, punctuation around it, repeats of the same code, or prose joined by a dash. Phones replace two hyphens with a dash, so `INV-418—2` and `INV-418—A` are refused like `INV-418--2`. A word after the dash counts as prose when it has at least two letters, no digits and is not all capitals. Any punctuation may surround a code, so №INV-418 and `INV-418؟` work again. [The table of cases](../rust/crates/evidence-store/tests/codes.rs) is the contract. Refuse when in doubt: a wrong exact match cites another document.
