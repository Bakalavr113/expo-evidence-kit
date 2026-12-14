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
