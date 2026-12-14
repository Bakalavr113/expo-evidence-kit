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
