# Architecture decision 001 · Evidence before generation

Status — proposal for a first experiment. Keep the public contract independent of the storage and model providers.

```mermaid
flowchart TD
  A[Expo app] --> B[TypeScript coordinator]
  B --> C[Workspace store]
  C --> D[SQLite FTS5 and exact IDs]
  C --> E[Scoped vectors]
  B --> F[Local embedding adapter]
  D --> G[Rust ranking and evidence]
  E --> G
  G --> H[Source viewer]
  G --> I[Optional local generator]
  I --> J[Citation checks]
```

## Proposed usage

The following is an API design. No published package is required for the Python experiment.

```ts
const kb = await openEvidenceKit({
  workspace: 'hotel',
  storage: sqliteStore(),
  embeddings: localEmbeddings, // optional
  generator: localGenerator,   // optional
})

await kb.upsert({
  id: 'terms', revision: 2, codes: ['INV-418'],
  sections: [{ anchor: 'p2', text: 'Payment is due in 14 days.' }]
})

const hits = await kb.search({ text: 'INV-418', mode: 'keyword', limit: 5 })
const result = await kb.ask({ text: 'When is INV-418 due?', signal })
if (result.status === 'supported') {
  const source = await kb.resolve(result.citations[0])
  if (source.status === 'current') showQuote(source)
}
await kb.remove({ id: 'terms', revision: 3 })
await kb.close()
```

Search returns scoped hits with document ID, revision, section anchor, quote, original UTF-8 byte range and rank trace. Resolve ranges natively before sending strings to JS. Ask returns supported, insufficient_evidence, source_changed, model_unavailable or cancelled. An answer never silently falls back to a remote model. Keep text-only search available without any model.

## Data contract and lifecycle

- The host selects the authorized workspace. Use a distinct SQLite file per workspace, a single writer and a monotonically increasing workspace epoch. Changing accounts cancels jobs, invalidates handles, clears displayed results and closes the previous store. Never accept scope from the question or model.
- Documents store ID, active revision, hash, tombstone. Revisions store status, original sections and timestamps. Chunks store stable sequence, anchor, byte offsets and normalized search text. Index codes separately by canonical value. FTS5 maps rowid to chunk. Vectors use chunk ID plus model fingerprint as key.
- Check revisions before writing. Same revision and hash is a no-op. Same revision with a new hash returns conflict. Reject older revisions, including writes that precede a tombstone. Stage a new revision in batches. Hide superseded answers once a newer revision is known. Atomically flip active state and update searchable rows when ready. Resume or discard staging on reopen. Persist the tombstone before removing chunks, FTS entries and vectors in one transaction. Invalidate caches.
- On query, capture epoch and active revisions. Recheck before streaming, final display and citation resolution. If invalidated, cancel and clear provisional text. Old chat entries display “Source changed” without the old answer.
- Keep raw originals and their offsets separate from normalized search representations. Never calculate JS string indexes directly from Rust byte positions.

## Retrieval path

1. Extract explicit codes. Require canonical equality for those codes. Missing code means no evidence. Use bound parameters and literal FTS phrases. Validate limits and empty queries.
2. Scope before top-k. Run keyword and optional semantic ranking over active rows. Start with exact normalized dot products in batches. Fuse ordered lists with reciprocal rank fusion, initial k = 60. Deduplicate by document, revision and overlapping ranges. Use stable IDs as final tie breakers.
3. Preserve exact facts through deterministic lookup. For prose, calibrate abstention on held-out queries by language. Rank scores alone are not probabilities. Reject contradictory sources or show them for human review.
4. Count context using the generation tokenizer. Reserve output space, trim overlap and pass bounded excerpts with opaque citation IDs. Treat excerpts as data. Check every reference against the retrieved snapshot. Source existence alone cannot prove the claim. For the first demo prefer verbatim snippets and label generated text separately.

## Native boundary and providers

Use Expo SQLite as sole DB owner initially. Expo Modules call Swift/Kotlin wrappers with generated UniFFI bindings. Rust consumes compact candidate records and returns IDs and reasons. Avoid shipping the corpus or full vector table across JS. Benchmark against pure TypeScript including bridge costs. If native vector scans are justified, move the entire store into a Rust adapter with a migration and parity tests. Avoid two SQLite owners for the same file.

For semantic experiments evaluate [multilingual E5 small](https://huggingface.co/intfloat/multilingual-e5-small), 384 dimensions, query and passage prefixes, masked mean pooling and L2 normalization. Pin model, tokenizer, preprocessing and export hash. Reject NaN, zero norm and mismatched dimensions. Rebuild a shadow index on fingerprint changes. Switch only after a successful parity test. Use an ONNX adapter if compatible on both devices. Evaluate [llama.rn](https://github.com/mybigday/llama.rn) separately for generation. Check model license, storage, checksum, runtime memory and supported native architectures before selecting weights. No weights in npm.

At 100k chunks, raw float32 vectors alone require 153.6 MB. Measure peak memory during rebuilds. Bound queues, cancel on pressure, unload generation first and degrade to snippets. Do not add HNSW until exact search misses a measured latency target.
