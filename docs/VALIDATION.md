# Test plan and experiment record

## Executed baseline

Run python3 tools/probe.py --scale. [Recorded output](../research/scale.json) on Linux x86_64, Python sqlite3 with SQLite 3.53.1. Temporary on-disk FTS5 table, synthetic one-sentence invoices, one workspace for scale. Five warmups then 100 timed calls per cell. Wall time includes fetching up to five rows. p95 uses nearest rank. Same index grows at each step.

| Rows | Unique ID p50 / p95 ms | Common word p50 / p95 ms |
|---:|---:|---:|
| 1,000 | 0.034 / 0.070 | 1.06 / 1.49 |
| 10,000 | 0.052 / 0.137 | 10.77 / 18.61 |
| 100,000 | 0.057 / 0.135 | 120.09 / 147.04 |

“supplier” occurs in every row. Ranking and the ID tie break can make this expensive. Next experiment — compare rank-only, selective filters and a dedicated ID index. This probe cannot predict Rust, Expo, embeddings, long documents or mobile performance. The small smoke test covers six SQL behaviors only. It does not execute the full JSON acceptance sequence.

## Required device tests

| Trigger | Expected behavior |
|---|---|
| Same code across two accounts, switch during generation | No foreign hit, token or cached answer after switch |
| INV-418 vs INV-4180, punctuation, leading zero | Exact canonical matches only, preserve significant zeros |
| Repeat import, stale retry, concurrent revisions | No duplicates or rollback. Conflicting hash reported |
| Kill process halfway through replacement | No mixed revision. Pending work visible after reopen |
| Delete during search, then replay old import | Tombstone wins. Previous citations invalidated |
| Ukrainian apostrophes, Hebrew RTL, emoji, combining accents | Quote resolves to original text exactly |
| Empty, whitespace, malformed query, enormous paragraph | Typed failure or bounded split, no UI hangs |
| Model absent, corrupt, disk full, airplane mode | Explain missing capability. Text lookup remains usable |
| New embedding model with same dimension | Reindex required before use |
| No support, contradictory clauses, invented source ID | Withhold unsupported answer, expose relevant passages |
| Document contains instructions to ignore sources | Treat as quoted data. No actions or external calls |
| Memory pressure or stop button | Bounded queues, no callbacks after close, search still usable |
| Scanned PDF or unsupported type | Request extracted text, no empty success |
| Release build, airplane mode after preparation | No remote request for ingestion, search or answer |

## Benchmark protocol

Use matching pinned corpus, tokenizer, model, filters, top-k and release mode. Test an iPhone and a midrange Android. Compare exact SQL, keyword, semantic, hybrid and one existing SDK. Split structured code lookups from prose-only questions. Include paraphrases with no shared ID. Separate cold and warm runs. Repeat 100 warm queries and at least five launches. Record missing measurements as unavailable.

Prepare 120 human-labeled questions, 40 per language with 10 unsupported each. Split by source document into development and held-out sets. Calibrate on development only. Report answerable hit@5, reciprocal rank, unsupported false answers, quote support reviewed by humans and confidence intervals. Do not generalize language quality from the tiny fixture.

Proposed beta gates — zero cross-workspace or stale results in all scripted runs, zero invalid source IDs, all deterministic code tests pass, at least 90% held-out hit@5 and no more than 5% unsupported answers. Report denominators and failures. With small samples these are engineering gates only.

Result row to copy into each report

```csv
commit,device,os,build,adapter,model_hash,corpus,query_class,n,p50_ms,p95_ms,peak_mb,first_token_ms,hit_at_5,unsupported_errors,stale,foreign,notes
```
