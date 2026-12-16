# Multiple chunks per document · proposed mobile API

This is a design for a future binding revision. The current mobile API stores one chunk per section. A long section can occupy 16 KB while the default reranker sees only 384 tokens shared between the question, passage and three markers.

## Write contract

Keep the existing single-section upsert as a convenience. Add a document write carrying the ID, revision, effective date, codes and ordered sections. Each section has a unique anchor, original text and optional chunk ranges. Omitting ranges requests native splitting. Map every range to the existing store ChunkInput. One document revision, its text, chunks, codes and optional vectors commit together. Include the chunk layout in idempotency checks. Rechunking an existing revision requires a new revision.

Offsets are half-open UTF-8 bytes within the original section. JS string indices count UTF-16 code units, so the wrapper must offer a conversion helper or accept native splitting. Reject reversed, duplicate and out-of-bounds intervals, split code points, empty quotes and unknown anchors. Keep overlaps intentional and preserve source order by section and start offset.

## Splitting and inference

Run splitting on a native worker. Prefer paragraph and sentence boundaries. A tokenizer-aware splitter targets at most 190 passage tokens for the current model, leaving 190 question tokens and three markers with one spare token. Use a short overlap for context and guarantee forward progress on a single long word. Re-encode the final quote before accepting a boundary. A model-free splitter can use byte budgets but cannot promise a token limit. Flag overflow before verification and return candidates when coverage is incomplete. Never display an unscored suffix as verified.

Backfill by the existing document, revision, anchor, start and end address. Page requests by byte size as well as row count. Keep vectors in native memory when an embedder is available. Model replacement clears every revision's vectors. Dates and mandatory codes filter whole revisions before either channel ranks chunks.

## Retrieval and compatibility

Keep AND search and hybrid retrieval separate. Break ties by document then ordinal. Suppress overlapping ranges within the same section after fusion and before issuing the query ID, retaining enough results for the margin gate. Verify in exactly the returned order. Render one verified quote with its byte range. Exact lookup identifies a document, so provide paginated source browsing separately from its limited citation list. A document read must return all sections without reconstructing text from overlapping chunks.

Test repeated phrases, emoji, combining marks, adjacent ranges, overlap, scheduled deletion, rollback, cold reopen, model replacement and a relevant sentence after token 384. Compare recall, index size and device RSS before selecting overlap and maximum chunks per document.
