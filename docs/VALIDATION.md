# Test plan and experiment record

## T6 answerability gate

16 December 2026 · Release example with `EXPO_PUBLIC_GATE_PROBE=1` and the plugin option `reranker: true`. The [probe](../packages/expo-evidence-kit/example/gateProbe.ts) downloads the pinned int8 multilingual-reranker-small, seeds both fixture workspaces, and runs all 79 questions through hybrid search, the real model and `verify`. Passage and question embeddings are the recorded ones, so the embedding model did not run on the device.

| | iPhone 14 Pro, iOS 27 | iPhone 17 Pro simulator | Pixel 8 Pro emulator |
| :--- | ---: | ---: | ---: |
| Correct citations, of 53 answerable | 35 | 35 | 35 |
| Wrong citations, false support, leaks | 0 | 0 | 0 |
| Scoring per question, median | 112 ms | 135 ms | 108 ms |
| Scoring per question, slowest | 139 ms | 239 ms | 226 ms |
| Load from cache | 0.48 s | 1.04 s | 1.04 s |
| First open, with a 303 MB download | 11.7 s | 14.0 s | 53.4 s |
| Resident memory before, loaded, peak | 49, 594, 605 MB | 237, 436, 448 MB | 177, 535, 551 MB |
| Resident memory after `close()` | 275 MB | 312 MB | 223 MB |

The desktop recording has 34 correct answers for the same gate. Fusion adds one right passage that cosine alone left out of its top five. No score differed from the desktop by 0.00005 or more. On the host, scoring 25 questions one passage at a time changed no score by more than 0.0000014, so the batch does not matter. 18 answerable questions were refused. The fixture is small and synthetic, and 40 of its questions calibrated the threshold, so do not read zero false support as a guarantee.

Loading added 545 MB on the phone, twice the size of the model file. On the host, disabling prepacking, the memory arena or graph optimization did not lower the 447 MB load peak. Each row is one run. Phones with less memory, battery use and heat were not measured.

| App size | Without | With | Added |
| :--- | ---: | ---: | ---: |
| iOS app | 35.8 MB | 71.7 MB | 35.9 MB |
| iOS app, zipped | 10.7 MB | 21.2 MB | 10.5 MB |
| Android arm64 APK | 26.1 MB | 59.5 MB | 33.5 MB |
| Android arm64 APK, gzipped | 11.5 MB | 24.2 MB | 12.7 MB |

Zipped sizes approximate the store download. Both builds contain the fixtures. The builds without the reranker also passed the code probe on both virtual devices. Code shrinking with R8 was not tested.

The tokenizer matched Hugging Face `tokenizers` 0.22.1 on all 287 texts in `fixtures/reranker-tokens.json`. Repeat with `EVIDENCE_TOKENIZER=<tokenizer.json> cargo test -p evidence-ffi -- --ignored reference`.

On this day `download.onnxruntime.ai` served a certificate for another name, so CocoaPods could not fetch ONNX Runtime. The iOS builds used the 1.30.0 framework from Microsoft's NuGet package, checked against its published hash, and the Objective-C sources of the same tag. The podspec still names the official pod. The example therefore keeps the option off.

## T5 hybrid candidates

16 December 2026, macOS arm64, Rust 1.100.1. `cargo bench --locked -p evidence-store --bench store -- fused` in rust/, with 384-component pseudorandom vectors. Every chunk contains the common term and one in a hundred contains the rare one. Times cover eligibility, both channels, fusion and five citation reads. Both versions ran the same benchmark on the same machine within minutes. “Before” is commit a07f856.

| Query | Chunks | Before | After |
| :--- | ---: | ---: | ---: |
| Common term | 1,000 | 1.63 ms | 0.48 ms |
| Common term | 10,000 | 22.9 ms | 4.46 ms |
| Common term | 100,000 | 233 ms | 46.1 ms |
| Rare term | 1,000 | 0.86 ms | 0.10 ms |
| Rare term | 10,000 | 11.8 ms | 0.65 ms |
| Rare term | 100,000 | 123 ms | 6.45 ms |
| Rare term, eligibility not cached | 1,000 | 0.86 ms | 0.58 ms |
| Rare term, eligibility not cached | 10,000 | 11.7 ms | 5.41 ms |
| Rare term, eligibility not cached | 100,000 | 121 ms | 64.5 ms |

An earlier run with identical vectors measured 360 ms at 100,000 chunks. It used a different corpus and a busier machine. These timings do not compare with the TypeScript exact scan, which has no eligibility or keyword step.

The Release example with `EXPO_PUBLIC_CODE_PROBE=1` passed on an iPhone 17 Pro simulator (iOS 26.5) and a Pixel 8 Pro emulator (API 35). It backfills vectors, refuses a bad update by index, checks tie order, ranks, dated candidates and equality after reopening through the native bridge. It uses toy two-dimensional vectors and no model. The first iOS run failed because the probe compared JSON text and Swift dictionaries have no stable key order. The probe now compares fields. Only iOS was rebuilt after that change. Physical devices remain T7.

Built `cargo build --locked --release -p evidence-store --example load --target aarch64-apple-ios-sim` and ran the executable via `xcrun simctl spawn booted` on iOS 26.5. The probe writes 100k synthetic 384-dimensional vectors, closes the workspace and times reopen through worker completion in the same process. The paged loader took 743 ms with varied vectors. Host `ps` sampling at roughly 50 ms intervals recorded a peak of 76,480 KiB (74.7 MiB) immediately after readiness, falling to 22,048 KiB by the end of the three-second hold. The earlier single-snapshot implementation took 2.689 s with 41,056 KiB sampled immediately after readiness. The initial constant-vector probe took 336 ms. These are single observations under differing host load. The low RSS readings cannot establish a memory budget. Vector components alone occupy 153.6 MB before row IDs, spare capacity, maps and SQLite. Repeat on device with a memory profiler.

## Store hardening

16 December 2026 · macOS arm64, Rust 1.100.1. The review measured 1,000 documents with 1, 10 and 100 revisions each. A search for a word present in every document took 1.8, 9.9 and 78.1 ms before the change, as the mean of five calls. Criterion now reports 0.71, 0.73 and 0.86 ms (`cargo bench -p evidence-store --bench store`). The two methods differ, so compare the growth and not the absolute values.

Replacing 100 documents now takes 8.0, 7.6 and 10.1 ms at 1k, 10k and 100k documents. T1 recorded 5.4, 2.7 and 1.7 ms. The new write erases the replaced text and its index terms. Exact lookup stayed at 9 µs and `read_row` at 2 µs.

Disabling any one of nine protections, such as `secure_delete`, the log truncation or the pruning, makes at least one regression test fail. The SQLite index and the in-memory reference return the same documents for 46 words in Cyrillic, Latin, Devanagari, Bengali, Tamil, Thai, Arabic, Hebrew, Japanese and Korean.

The Release example with `EXPO_PUBLIC_CODE_PROBE=1` passed on an iPhone 17 Pro simulator (iOS 26.5) and a Pixel 8 Pro emulator (API 35). It covers codes, scheduled conflicts, dated reads, ambiguity, compaction and deletion counts through the native bridge. Physical devices and the 100k write probe were not repeated.

## T4 configurable codes

15 December 2026 · Release example with `EXPO_PUBLIC_CODE_PROBE=1` on clean virtual devices. The [probe](../packages/expo-evidence-kit/example/codeProbe.ts) uses the Library screen’s open and search functions. It seeds Purchasing, queries through the native bridge, closes the handle, reopens and repeats. Each pass checks two supported citations and four rejections.

| Device | Before reopen | After reopen |
|---|---|---|
| iPhone 17 Pro simulator, iOS 26.5 | 6/6 | 6/6 |
| Pixel 8 Pro emulator, Android API 35 arm64 | 6/6 | 6/6 |

Both devices returned PO-A7 and PO-127 in prose with the expected workspace, document ID, code and UTF-8 quote length. Both rejected two distinct codes, a fullwidth letter, a body case change and a trailing combining mark. Host tests also cover fullwidth digits, Cyrillic lookalikes, duplicate active documents, forced rollback after deletes, preservation of vectors and tombstones, and narrowing a pattern across more than two pages of codes. These are correctness checks. No mobile latency claim follows from them.

## T1 SQLite store

15 December 2026 · macOS 26.6.2 arm64 · Rust 1.100.1 · bundled SQLite, WAL and synchronous FULL. Run `cargo bench --locked -p evidence-store --bench store` from rust/. Criterion used 20 samples, one second of warmup and three seconds of requested measurement per case. Central time estimates follow.

| Active documents | Apply 100 revisions | Warm exact lookup |
| ---: | ---: | ---: |
| 1,000 | 5.442 ms | 9.024 µs |
| 10,000 | 2.748 ms | 9.242 µs |
| 100,000 | 1.662 ms | 9.292 µs |

Each synthetic document starts with one short English chunk and one distinct code. Lookup repeatedly requests the middle code before updates. Writes rotate through existing documents with fresh revisions and include validation, analysis, indexing and commit. Input generation is outside the timer. History grows during sampling, especially per document in smaller corpora. The write estimates do not establish that larger stores write faster. No embeddings, native bridge or phone are involved.

The original durability test ran 20 SIGKILL rounds with its ignore attribute still present. A separate enabled test waits for a successful two-document commit, kills the looping writer and requires both recovered citations to agree on revision and text.

## Physical iPhone comparison · 15 December 2026

[Raw results](../research/iphone-release.json). iPhone 14 Pro (A16), iOS 27.2.1, Release build with Hermes, connected by USB. The playground generated the same synthetic 384-dimensional vectors in both engines in batches of 1,000 and verified all 25 ordered top-five IDs and scores before recording. Each size ran once on a fresh launch. Scan is the median of five accumulated query times. Elapsed covers preparation, warmups, five queries, transport and merging. Max gap is the longest JS frame interval. Memory is a process RSS sample in MB.

| Vectors | Rust scan ms | Hermes scan ms | Ratio | Elapsed ms Rust / Hermes | Max gap ms Rust / Hermes | RSS MB Rust / Hermes |
|---:|---:|---:|---:|---:|---:|---:|
| 1,000 | 0.31 | 7.0 | 23× | 14 / 110 | 13 / 110 | 57 / 61 |
| 10,000 | 1.45 | 69.7 | 48× | 60 / 808 | 17 / 94 | 59 / 75 |
| 100,000 | 6.23 | 697.4 | 112× | 212 / 7,936 | 17 / 79 | 63 / 88 |
| 250,000 | 14.19 | 1749.6 | 123× | 464 / 19,876 | 17 / 80 | 64 / 90 |

At 250,000 vectors Rust scanned in 14 ms and Hermes in 1.75 s per query. Hermes skipped 499 frame intervals during its stage and Rust none. The same workload on the Pixel 8 Pro emulator took 23–24 ms in Rust and 855–863 ms in Hermes. These are single runs on one phone with the device warm from earlier runs. Thermal state, battery level and background activity were not controlled.

To repeat, build the example with `EXPO_PUBLIC_BENCH_SIZE` set to one of 1000, 10000, 100000 or 250000. The app opens the comparison, runs it and appends the report to `Documents/SQLite/bench-report.db`. Copy that file with `xcrun devicectl device copy from --domain-type appDataContainer --domain-identifier dev.evidencekit.playground`.

## Semantic acceptance · 15 December 2026

[Raw results](../research/semantic-e5.json) from [fixtures/semantic.json](../fixtures/semantic.json): 79 synthetic queries over 26 stored English passages in two workspaces. The history includes one superseded revision, two deletions, a payment revision that takes effect on 1 January 2027 and a wine policy deleted from that date. Queries are evaluated as of 15 December 2026 unless they set their own date. They paraphrase the passages without shared keywords in English, Ukrainian and Hebrew, or ask what no eligible source answers. Ten hard negatives sit close to an eligible passage that does not answer them, such as paying by credit card. Embeddings come from Xenova/multilingual-e5-small at revision 761b726, int8 ONNX, with E5 prefixes, mean pooling and L2 normalization. Ranking runs through `Snapshot` in evidence-core, top three. Every query also receives every ineligible revision of its workspace (older or not yet effective) and every document of the other workspace as keyword candidates with the highest score.

| Mode | Hit@1 | Hit@3 | Correct abstentions | Workspace leaks | Ineligible citations |
|---|---:|---:|---:|---:|---:|
| Keyword (BM25, AND) | 4/53 | 4/53 | 26/26 | 0 | 0 |
| Vector | 41/53 | 49/53 | 0/26 | 0 | 0 |
| Hybrid (RRF) | 41/53 | 49/53 | 0/26 | 0 | 0 |

Vector Hit@1 by class: effective date 5/5, Ukrainian 9/12, English paraphrase 10/16, Hebrew 7/10, literal 4/4, other workspace 6/6. No mode cited a revision before its effective date or after its deletion date. Hybrid equals vector because the AND keyword channel matches only literal queries. The example exits with an error on any leak or ineligible citation, and CI runs it on the recorded vectors.

Vector search never abstains. Top-1 cosine for correct answers ranged 0.747–0.897 and for questions without an eligible answer 0.721–0.847, so raw similarity cannot implement "no current source". The answerability study below addresses this.

Reproduce with `npm --prefix tools/semantic ci`, `node tools/semantic/embed.mjs` and `cargo run --locked --release -p evidence-store --example semantic` from rust/. The embedding run downloads model weights into node_modules.

## Answerability gate · 15 December 2026

[Raw results](../research/answerability.json) from [tools/semantic/answerability.mjs](../tools/semantic/answerability.mjs). Same fixture, dates and embeddings. Exact cosine selects the top five eligible passages in the query's workspace on the query date. A gate then shows the top passage as supported or answers "no current source". Thresholds are chosen on the calibration split (27 answerable, 13 without an answer) and reported on the held-out test split (26 and 13). *Strict* is the lowest threshold with no false support and no wrong citation on calibration. *Balanced* maximizes correct decisions on calibration.

| Gate on test split | Rule | Correct | Wrong citation | False abstention | False support | Correct abstention |
|---|---|---:|---:|---:|---:|---:|
| Cosine top-1 | balanced | 18 | 7 | 1 | 7 | 6/13 |
| Cosine top-1 | strict | 6 | 0 | 20 | 0 | 13/13 |
| Cosine margin | balanced | 14 | 0 | 12 | 3 | 10/13 |
| mmarco-mMiniLMv2 score | strict | 15 | 1 | 10 | 0 | 13/13 |
| mmarco-mMiniLMv2 margin | balanced | 23 | 3 | 0 | 4 | 9/13 |
| **mmBERT-small score** | strict | **20** | **0** | 6 | **0** | 13/13 |
| mmBERT-small score | balanced | 24 | 1 | 1 | 2 | 11/13 |
| gte-multilingual-base score | strict | 11 | 0 | 15 | 0 | 13/13 |
| gte-multilingual-base score | balanced | 23 | 3 | 0 | 8 | 5/13 |
| **bge-reranker-v2-m3 margin** | strict | **23** | **0** | 3 | **0** | 13/13 |

| Reranker | Model, pinned revision in the script | int8 size | Hit@1 after reranking | Host ms per query |
|---|---|---:|---:|---:|
| Cosine only | — | — | 41/53 | — |
| mmarco-mMiniLMv2-L12 | cross-encoder/mmarco-mMiniLMv2-L12-H384-v1 | 119 MB | 47/53 | 11 |
| multilingual-reranker-small mmBERT | Horizon-Labs/multilingual-reranker-small | 268 MB | 48/53 | 46 |
| gte-multilingual-reranker-base | onnx-community/gte-multilingual-reranker-base | 341 MB | 47/53 | 35 |
| bge-reranker-v2-m3 | onnx-community/bge-reranker-v2-m3-ONNX | 571 MB | 50/53 | 85 |

All four rerankers are Apache-2.0 multilingual cross-encoders. Host time covers tokenization and one batched forward pass over five pairs on a Mac with onnxruntime 1.30 through transformers.js 4.3.2, excluding model loading. gte-multilingual-reranker-base runs directly through onnxruntime because transformers.js lacks its architecture.

Two gates had no wrong citation and no false support: bge-reranker-v2-m3 with a margin (23 of 26) and mmBERT-small with a score threshold (20 of 26, under half the size). The smallest model, mmarco-mMiniLMv2, could not avoid false support without dropping to 15 of 26. gte-multilingual-base reranked well but its scores separated answerable from unanswerable questions poorly. No reranker can cite another workspace or an ineligible revision, because each only reorders passages the snapshot already admitted.

[fixtures/semantic-scores.json](../fixtures/semantic-scores.json) records the candidates, both gates' scores and their decisions for every query, so the store tests replay the gate without models. Phone latency, memory and app size are unmeasured. The test split has 39 questions, one embedding model, synthetic short passages and a single run. Treat thresholds as provisional.

Reproduce with `node tools/semantic/answerability.mjs` after the embedding step. It downloads all four reranker models into node_modules and rewrites both result files.

## Exact vector search with sqlite-vec · 15 December 2026

[Raw results](../research/sqlite-vec-comparison.json). The same deterministic 384-dimensional vectors and 100 distinct queries per size as the Rust and Node comparison. sqlite-vec 0.1.9 uses a vec0 table with cosine distance, in an in-memory database through node:sqlite in Node 22.13.0. All 400 top-five lists matched Rust in order. The largest score difference was 2.5e-7, from float32 scoring. Latencies are milliseconds per search, p50 / p95.

| Vectors | Rust | sqlite-vec | Node |
|---:|---:|---:|---:|
| 1,000 | 0.051 / 0.054 | 0.30 / 0.32 | 0.49 / 0.50 |
| 10,000 | 0.44 / 0.46 | 2.91 / 2.94 | 4.83 / 4.91 |
| 100,000 | 4.32 / 4.86 | 31.2 / 31.6 | 49.3 / 50.1 |
| 250,000 | 10.8 / 11.4 | 73.1 / 79.6 | 123.6 / 129.2 |

At 250,000 vectors the sqlite-vec median was 6.8 times the Rust median. Ingesting 250,000 vectors into vec0 took 3.7 s in one transaction. sqlite-vec times include the node:sqlite call and row conversion, which is small at this scale. Quantized vec0 columns, disk-backed databases, memory and phones were not measured. Reproduce with `npm --prefix tools/sqlite-vec ci` and `python3 tools/compare.py --sqlite-vec`.

## E06 host comparison

See the [result sheet](E06.md) for fixture outcomes, installation time, adapter code, query percentiles and limitations.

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

## Rust vector baseline · 14 December 2026

Run the [README commands](../README.md#rust-core) with the workspace lockfile. Apple Silicon macOS, Rust 1.100.1, optimized Criterion bench profile, 384 synthetic f32 components, 1 s warmup and 2 s measurement per operation, 50 samples. Inputs are generated outside the timed loop. Validation is included. Normalization includes output allocation and drop.

| Operation | Criterion estimate (ns) | Reported interval (ns) |
|---|---:|---:|
| dot_product | 290.30 | 288.93–292.40 |
| magnitude | 228.03 | 226.41–229.79 |
| cosine_similarity | 767.53 | 755.25–781.26 |
| normalize | 396.83 | 386.21–410.69 |

Criterion flagged 13 of 50 dot-product samples as outliers. Repeat before using this short run for regression thresholds. These measurements cover individual calls on the host. Corpus scans, bridge costs, TypeScript comparisons and phone performance remain unmeasured.

## Exact top-5 host comparison · 14 December 2026

Apple Silicon macOS, Rust 1.100.1 optimized and Node 22.13.0. Run sequentially from the repository root.

```sh
(cd rust && cargo bench --bench search -- --compare-host)
node --experimental-strip-types tools/search.mts
```

| Active vectors | Rust p50 / p95 ms | Node TypeScript p50 / p95 ms |
|---:|---:|---:|
| 1,000 | 0.2972 / 0.3091 | 0.5887 / 0.6488 |
| 10,000 | 2.9759 / 3.0678 | 5.9255 / 6.0125 |
| 100,000 | 29.5235 / 30.1870 | 60.0121 / 60.4228 |

Both programs generate 384 components per row using the same wrapping 32-bit recurrence seeded by row number, with seed zero for the fixed query. Five warmups precede 100 timed calls per size. Percentiles use nearest rank. Timings include query normalization, validated dot products and bounded sorted selection. Ingestion is excluded. All three ordered ID lists matched across runtimes.

This is a warm single-query comparison. Rust iterates a BTreeMap and Node iterates an ordered array of active rows. Node implements the scan only. Neither measures a bridge, Hermes, device memory pressure or real-world retrieval quality. For a separate Criterion run use `cd rust && cargo bench --bench search`.

## Milestone 3 · Chunk retrieval

From rust/ run `cargo test --test evidence` and `cargo bench --bench evidence -- --warm-up-time 1 --measurement-time 2 --sample-size 50`. Five integration tests exercise foreign, stale and missing keys, duplicate and overlapping evidence, deterministic ties, adjacent multilingual ranges, failed ingestion and query validation.

Apple Silicon host, 500 synthetic documents with two overlapping 384-dimensional chunks each, fixed query, top five. Criterion estimated 317.87 µs (306.08–335.03 µs) with six high outliers among 50 samples. Includes query normalization, scoring, sorting, overlap suppression and citation construction. Snapshot construction is excluded.

## Milestone 4 · Hybrid retrieval

Run `cargo bench --bench evidence -- hybrid --warm-up-time 1 --measurement-time 2 --sample-size 50` from rust/. Same 1,000 chunks as Milestone 3 plus 100 precomputed keyword hits, no code constraint, top five. Host Criterion estimate 460.42 µs (453.84–467.72 µs), three high outliers. Includes the vector scan, fusion and citation selection. Excludes keyword retrieval, embedding generation, indexing and mobile bridge costs.

## E01 · TypeScript acceptance baseline

Node 22.13.0 and TypeScript 5.9.3 passed strict checking and three local tests. All 13 steps in fixtures/cases.json completed with five search and two ask assertions. Additional checks cover significant zeros, near codes, ambiguous questions, retry conflicts and stale imports after reopening a deletion. Injecting a foreign workspace with a correct quote caused the runner to reject the result as expected. See README for reproduction.

## E02 · Native development build log · 14 December 2026

Node 22.13.0, Expo 58.1.3, expo-dev-client 58.0.23, React 19.3.0, React Native 0.88.1, Rust 1.100.1 (standalone only). The SDK recommended RN 0.88.2. The installed template pinned 0.88.1 and Android compiled Expo Modules Core from source. Recheck the patch before release. Offline Metro warned about manifest assets. The playground uses system text.

| Target | Build | Observed result |
|---|---|---|
| iPhone 17 simulator, iOS 26.5 arm64 | Xcode 26.5, CocoaPods 1.16.2, Debug | [Round trip passed](screenshots/ios-probe.png) |
| Pixel 8 Pro emulator, Android API 35 arm64 | Java 21.0.5, compile SDK 37, NDK 27.1.12297006, Kotlin 2.2.10, assembleDebug | [Round trip passed](screenshots/android-probe.png) |

Installed and launched both clients against local Metro. The app compared the platform and multilingual string returned by the native AsyncFunction. Clean offline npm installs using the populated cache, TypeScript build, playground type check, module lint and two mocked Jest tests passed. See the [module README](../packages/expo-evidence-kit/README.md) for reproduction. Physical phones, release builds and Rust bindings remain untested.

## E04 part 1 · Binding smoke tests

T3 reran `tools/test-bindings.sh` with UniFFI 0.29.4. Swift and Kotlin both passed cosine similarity and dimension errors, plus a typed workspace test. A conflict at index 1 rolled back the first insertion and the original PO-A1 citation remained readable.

On Apple Silicon macOS with Rust 1.100.1, Xcode 26.5, Java 21 and Gradle 9.4.1, run the following from the root. Set GRADLE_HOME to the unpacked distribution. The test reuses its Kotlin 2.3.0 compiler and JNA 5.17.0 jars. No global Kotlin installation is required.

```sh
tools/generate-bindings.sh
GRADLE_HOME=$(echo "$HOME"/.gradle/wrapper/dists/gradle-9.4.1-bin/*/gradle-9.4.1) tools/test-bindings.sh
```

Swift linked the host static archive and Kotlin loaded the host dynamic library. Each reported 0.7999999928474427 for [1,0,0] and [0.8,0.6,0], within 1e-6 of 0.8. Both caught a typed dimension mismatch with lengths 1 and 2. The generated Kotlin code emitted a redundant conversion warning. Swift also passed type checking for the arm64 iOS simulator SDK.

Reproduce mobile release libraries from rust/ on macOS with cargo-ndk 4.1.2 and NDK 27.1.12297006.

```sh
cargo build --locked -p evidence-ffi --lib --release --target aarch64-apple-ios --target aarch64-apple-ios-sim --target x86_64-apple-ios
ANDROID_NDK_HOME="$HOME/Library/Android/sdk/ndk/27.1.12297006" cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -P 24 build --locked -p evidence-ffi --lib --release
```

Verified the exported cosine symbol in all three Apple archives and three Android shared libraries. These checks cover compilation and exports. Expo linking and execution of Rust on mobile remain pending.

## E04 part 2 · Expo to Rust

Using the E02 development environment, built release Rust libraries, linked them into debug apps and launched against local Metro. Both [iPhone 17 iOS 26.5](screenshots/ios-rust.png) and [Pixel 8 Pro API 35](screenshots/android-rust.png) passed. The playground verifies the multilingual echo, compares cosine similarity with 0.8 within 1e-6 and requires ERR_DIMENSION_MISMATCH for lengths one and two. The Android emulator needed a System UI wait during startup. Offline Metro warned about manifest assets. Neither prevented the check.

Rebuild using the [module instructions](../packages/expo-evidence-kit/README.md). TypeScript build, lint, three Jest tests and example type checking passed. This run measures correctness only.

## Variable-query scale run · 14 December 2026

[Vector results](../research/vector-scale.json) and [SQLite probe](../research/sqlite-macos.json) are separate desktop runs. Reproduce from the root with `python3 tools/compare.py` and `python3 tools/probe.py --scale`. The original single-query baseline above remains for historical comparison.

On macOS ARM64, Rust 1.100.1 and Node 22.13.0 used the previous 384-component generator, a growing corpus with row seeds 1 through N and independent query seeds 1,000,000 through 1,000,104 per size. The first five are warmups. Query generation and output are outside the timed interval. Each reported percentile uses nearest rank. Optimized Rust ran first, followed by Node. Every one of 400 result lists matched on all five ordered IDs and absolute score tolerance 1e-10. Different layouts, fixed execution order and one host limit generalization. Parity between implementations does not establish semantic relevance.

The [demo](demo/comparison.mp4) animates measured p50 values with a per-size scale and ends with the actual Expo simulator screenshots. It is a replay of saved data. Regenerate with `python3 tools/demo.py` on macOS with Arial, Pillow and FFmpeg on PATH. The GIF is a reduced-frame-rate preview.

Regression tests include all byte ranges around a multilingual string, signed zero, nonfinite stale candidates, 100,000 duplicate votes, 10,000 document revisions and deletions, revision ceilings, conflicting invoice sources and invalid Unicode workspace identifiers. The desktop reference conservatively abstains on multiple active sources for the same code.

## Mobile comparison

[Recorded data](../research/mobile-debug.json) · [Android capture](../docs/demo/mobile.mp4) · [Run locally](../packages/expo-evidence-kit/README.md)

Development builds on Apple Silicon used Hermes and optimized Rust via UniFFI. Rows below follow execution order. Each scan value is the median of five accumulated query times in milliseconds. There is one recording in the dataset. Its numbers appear in the video. Only 10K was run on iOS.

| Device | Vectors | First | Rust ms | TypeScript ms | Context |
|---|---:|---|---:|---:|---|
| iPhone 17 simulator | 10,000 | Rust | 3.14 | 289.53 | Launch |
| Pixel 8 Pro emulator | 10,000 | Rust | 10.25 | 428.45 | Launch |
| Pixel | 1,000 | JS | 0.33 | 37.34 | Before recording |
| Pixel | 10,000 | Rust | 23.35 | 234.90 | Screen recording |
| Pixel | 100,000 | JS | 73.61 | 1,995.39 | [Result](screenshots/android-100000.png) |
| Pixel | 250,000 | Rust | 200.39 | 4,480.00 | [Result](screenshots/android-250000.png) |
| Pixel | 10,000 | JS | 4.37 | 174.97 | Android frame check |

Both engines use the desktop generator with row seeds 1 through N. Each batch builds 1,000 normalized 384-dimensional f32 vectors, warms up with seed 1,000,000 and runs seeds 1,000,001 through 1,000,005. The timer includes query normalization and exact local top-five selection. It excludes data generation, ingestion, bridge calls, scheduling and cross-batch merging. Each query repeats normalization per batch. These timings cannot be compared directly to a single resident corpus scan. IDs must match in order and each absolute score difference must be at most 1e-10.

- **JS responsiveness** measures intervals between requestAnimationFrame callbacks during each complete stage, including setup and scheduler delays. The JSON fields maxGap and late report the largest interval in ms and count above 33⅓ ms. A JavaScript gap does not prove a dropped display frame.
- **Android rendering** used adb shell dumpsys gfxinfo dev.evidencekit.playground reset before the last 10K run and a read after completion. Android marked 13 of 30 rendered frames janky with a 29 ms p95. This covers both engines and app rendering together, so no per-engine attribution is possible.
- **Memory** is the highest sampled whole-process resident size, in decimal MB, after building each batch. iOS uses mach task info and Android reads VmRSS. A negative value means unavailable. The measurements include caches and retained allocations from previous runs.
- **Echo** is the median of 11 small string round trips through Expo. This estimates basic native dispatch overhead only. It excludes UniFFI and does not measure large-payload serialization.

The screen recording was captured on the Pixel emulator and trimmed to 12 seconds at original speed. The 10K repeats vary substantially. Report production performance only after repeated release runs on physical devices with both orders.

## Exact scan review · 14 December 2026

[Paired Rust runs](../research/scan-revisions.json) · [Optimized Rust and Node](../research/scan-comparison.json)

Compared the compiled search benchmark from `b94b5c7` with the revised code on macOS ARM64 using the same Rust 1.100.1 bench profile. Three pairs ran sequentially in old/new, new/old, old/new order. Each invocation uses the variable-query workload described above. Pool the 300 measured queries per size per implementation and take nearest-rank percentiles. All 1,200 comparisons agreed on all five ordered IDs and numeric scores with zero tolerance. Repeated inputs are intentional. This is a timing comparison on one host, with potential scheduling, clock and cache effects.

| Vectors | Old p50 / p95 ms | Revised p50 / p95 ms | p50 speedup |
|---:|---:|---:|---:|
| 1,000 | 0.276 / 0.691 | 0.070 / 0.088 | 3.93× |
| 10,000 | 2.836 / 2.911 | 0.682 / 0.750 | 4.16× |
| 100,000 | 28.483 / 28.845 | 10.134 / 10.600 | 2.81× |
| 250,000 | 71.850 / 73.806 | 25.363 / 26.506 | 2.83× |

The separate Rust and Node run used the same deterministic inputs and 1e-10 absolute score tolerance. Both validate at normalization time and avoid inserting low-scoring rows once the top five are full. All 400 comparisons passed. The numbers in the original [video](demo/comparison.mp4) predate both optimizations.

To compare revisions from the repository root, build the original search benchmark in a temporary directory. The baseline must support `--scale` and use the same generator. The script runs only the supplied executable and the local Cargo benchmark in baseline mode.

```sh
old=$(mktemp -d)
git archive b94b5c7 rust | tar -x -C "$old"
cargo bench --locked --manifest-path "$old/rust/Cargo.toml" --bench search \
  --no-run --message-format=json > "$old/build.jsonl"
python3 - "$old" <<'PY'
import json, pathlib, shutil, sys
root = pathlib.Path(sys.argv[1])
with (root / "build.jsonl").open() as lines:
    exe, = [m["executable"] for m in map(json.loads, lines)
            if m.get("executable") and m["target"]["name"] == "search"]
shutil.copy2(exe, root / "search-b94b5c7")
PY
python3 tools/compare.py --baseline "$old/search-b94b5c7"
python3 tools/compare.py
```

Criterion used 500 documents, two overlapping 384-dimensional chunks per document, a limit of five and 100 keyword candidates for hybrid search. Point estimates for exact citation retrieval fell from 312.98 to 78.61 µs and hybrid retrieval from 433.28 to 147.72 µs. These are Criterion estimates for a fixed query. Reproduce in `rust/` with the first command on the old version and the second on the new version, sharing the same Criterion output directory.

```sh
cargo bench --locked --bench evidence -- --warm-up-time 1 --measurement-time 2 --sample-size 50 --save-baseline review
cargo bench --locked --bench evidence -- --warm-up-time 1 --measurement-time 2 --sample-size 50 --baseline review
```

Regression tests compare batched scores bit for bit with checked scalar accumulation across full groups and every tail length, including extreme finite floats, subnormal inputs, deleted rows, ties, limits and dimensions 1, 3, 8, 383, 384 and 385. Further tests force overlap suppression to exhaust the selected prefix and compare local hybrid results to independent external fusion with stale hits, duplicate votes and required codes. Jest checks deterministic Rust reference IDs, timing over fast batches and cancellation while frame callbacks are suspended.

## Android release comparison

[Eight measured runs](../research/android-release.json) · [250K screen](screenshots/android-release-250000.png) · [Build commands](../packages/expo-evidence-kit/README.md)

Pixel 8 Pro API 35 arm64 emulator on Apple Silicon. Local release APK with Hermes, optimized Rust, R8 and the example's debug signing configuration. These measurements follow the scan and frame scheduling changes. The first release build exposed a JNA dependency on desktop AWT symbols. Adding consumer rules to the module allowed R8 to complete and the app to pass native diagnostics and ranking checks.

The first row includes the first benchmark after launching the app. Each size was exercised in both engine orders. Each stage builds batches of 1,000 vectors as in the original [mobile comparison](#mobile-comparison). All eight runs checked all 25 final IDs and scores within 1e-10. Elapsed time spans setup, generation, warmups, all five queries, transport, progress callbacks, merging and frame waits, excluding initial diagnostics, final parity checks and display. The scan column reports the median of the five accumulated query times. These two columns time different workloads.

| Vectors | First | Scan Rust / Hermes, ms | Elapsed Rust / Hermes, ms |
|---:|---|---:|---:|
| 10,000 | Rust | 4.30 / 55.06 | 331.8 / 785.9 |
| 10,000 | JS | 0.79 / 38.85 | 50.0 / 560.2 |
| 1,000 | Rust | 0.15 / 3.30 | 12.2 / 60.5 |
| 1,000 | JS | 0.07 / 3.39 | 5.1 / 56.9 |
| 100,000 | Rust | 9.86 / 352.86 | 353.1 / 5547.8 |
| 100,000 | JS | 9.05 / 335.68 | 332.5 / 5077.4 |
| 250,000 | Rust | 24.00 / 855.01 | 815.0 / 12960.4 |
| 250,000 | JS | 23.37 / 862.96 | 848.5 / 12885.0 |

During the two 250K Rust stages there were zero JS callback gaps over 33⅓ ms. Hermes stages had 30 and 23 such gaps. The original debug run and these release runs differ in build mode, algorithm and scheduling. Use the paired desktop results to isolate the Rust scan changes. A full-size resident index, embedding inference, storage and physical hardware remain unmeasured.

Separately, backgrounding during another 250K run stopped it at 42 percent. The foreground screen showed Stopped and a new 1K run passed. These interaction checks are outside the eight measured runs.

## Search API and lexical ranking · 15 December 2026

The original R01 regression returned a before z at limit one. The new test exercises frequency, length, exact-code filtering, updates and stable ties. Run in rust/ with the following command.

```sh
cargo bench --locked --bench lexical -- --warm-up-time 0.3 --measurement-time 1 --sample-size 10
```

| Sections | Common word | Same word with unique exact code |
|---:|---:|---:|
| 1,000 | 95.41 µs | 323 ns |
| 10,000 | 1.48 ms | 409 ns |
| 100,000 | 19.77 ms | 463 ns |

Criterion point estimates on macOS ARM64. Every synthetic section contains payment. Only one matches INV-418. Timings cover a warm in-memory lookup at limit five. File I/O, native dispatch, JSON conversion and display are excluded.

The [intermediate packed scan](../research/packed-preview.json) compared the first eight-lane tiled layout with the prior optimized binary saved as final. All 1,200 paired lists and scores matched. At 250K the p50 went from 25.198 to 10.764 ms. The subsequent swap-on-delete change has correctness tests. The timing file predates that change.

Rust tests exercise repeated close and reopen, conflicting writes, durable tombstones, failed writes, corrupt files, exclusive locks, 1,000 vector replacements and release of the final allocation. Jest checks generation invalidation, cancellation and repeated close. These exercise specific retention paths. No full heap leak analysis has been performed.

In the initial Android release library smoke check the query Київ matched the team note and INV-418 excluded INV-4180. Editing hotel terms to 21 days persisted revision 2 across a process restart. Restaurant terms remained 90 days. This check preceded the glass restyle.

The [final packed store](../research/packed-revisions.json) passed 1,200 paired comparisons after deletion compaction. At 250K, p50 fell from 27.16 to 11.13 ms and p95 from 32.15 to 12.12 ms. A [separate comparison](../research/packed-comparison.json) matched all 400 Node rankings with p50 of 11.06 ms in Rust and 130.95 ms in Node at 250K.

Release smoke checks on iPhone 17 Simulator (iOS 26.5) and Pixel 8 Pro emulator (API 35) verified library rendering. On Android the query payment ranked INV-4180 before INV-418. The Compare tab completed 10K with all 25 matches. See the [screenshots](../README.md).

## Workspace memory

[Measurements from 15 December 2026](../research/workspace-memory.json) use 10,000 short synthetic sections with shared payment text, distinct long IDs and distinct invoice codes, three open/close cycles and 50 top-five queries per cycle. The test corpus has a small shared vocabulary. Longer inputs and diverse vocabularies have different costs.

| Release workload | Observation |
|---|---|
| Isolated Rust test on Pixel 8 Pro API 35 arm64 emulator | VmHWM fell from 57,476 to 35,840 KiB, a 37.6% reduction. Both runs prepared files directly, opened three times, then simulated removal in memory on the final pass. |
| Expo app on the same Android emulator | RSS started at 143.8 MB, reached a sampled maximum of 219.3 MB during import, then measured 192.7, 195.5 and 190.1 MB after each close. The final dumpsys PSS was 85,960 KiB. |
| Expo app on iPhone 17 Simulator, iOS 26.5 | Host ps sampled 300 times with 100 ms sleeps through about 7,000 writes. The largest observed value was 230,624 KiB. The app reported 163.4 MB after all three passes. There is no full-run peak measurement for iOS. |

The dedicated Expo screen uses the actual public API, sequential writes, Hermes, native dispatch and storage. It excludes the separate synthetic vector comparison. RSS includes shared pages and reusable allocations. A stable series of close samples is insufficient to rule out leaks. These runs cannot establish physical device termination thresholds. Profile under memory pressure on the lowest supported hardware before release.

Use a clean disposable emulator with the [module instructions](../packages/expo-evidence-kit/README.md#memory-and-unicode). For the standalone Android test, build the evidence-ffi test executable using cargo ndk with arm64-v8a, API 24, test --release --locked -p evidence-ffi --lib --no-run. Push the resulting test executable to /data/local/tmp and run it with TMPDIR=/data/local/tmp and arguments memory_profile --ignored --nocapture. The Linux equivalent is cargo test --release -p evidence-ffi memory_profile -- --ignored --nocapture. The before run used the R01 index with a String copy per posting. The after run includes Unicode analysis, accounting and shared IDs.

## Invoice regression

15 December 2026 on macOS. The Rust SearchSession test native_invoice_fixture replays all 13 steps from fixtures/cases.json against temporary storage. Both fixture query operations use invoice lookup. It checks the workspace, ID, revision and quote for supported results and an empty hit list for missing evidence across replacement, reopen, deletion and account changes. Separate tests cover text-only mentions, near IDs, malformed Unicode boundaries, conflicting records and an abandoned staging file. The staging test simulates an incomplete write before rename. Power loss during filesystem flush remains untested.

Passed 47 workspace tests in each of debug and release, formatting, Clippy with all features and warnings denied, Python probe, six TypeScript acceptance tests, 15 Jest tests, lint, package build and example type checking. Rebuilt six Rust mobile targets, Android arm64 Release APK and iOS arm64 simulator Release app. Jest mocks the Expo bridge. The new lookup path still needs runtime verification on both phones.

## E05 storage comparison

15 December 2026 on macOS arm64. Expo SQLite 58.0.19, React Native 0.88.1, Release builds. [Probe source](../packages/expo-evidence-kit/example/storageProbe.ts) and [raw samples](../research/e05-storage.json). Each platform ran the shared 13 steps and checked FTS after replacement and deletion. The corpus then grew from 1k to 100k short synthetic invoices with one distinct searchable contract term and invoice code per row. SQLite ran first, then Rust in the same process using a separate store.

Writes are cumulative wall time including data generation. SQLite commits 100 records per statement under WAL. The original Rust path crossed the bridge and synced one JSON file per document. Reopen is one close followed by a timed open with warm filesystem caches. Query columns are means of 20 sequential requests for distinct recent rows, including the bridge. The keyword is selective. Frequent words and long sections can cost far more. SQLite size is page count times page size, excluding sidecars. RSS samples cover the whole process. They can miss transient peaks and cannot isolate either engine or prove leak freedom.

| Device | Store | Rows | Writes ms | Reopen ms | Exact ms | Keyword ms | RSS MB |
|---|---|---:|---:|---:|---:|---:|---:|
| android | SQLite | 1000 | 145 | 5.07 | 1.034 | 1 | 166.22 |
| android | SQLite | 10000 | 1323 | 1.85 | 0.779 | 1.51 | 169.18 |
| android | SQLite | 100000 | 8767 | 1.1 | 0.321 | 0.496 | 174.36 |
| android | Rust JSON | 1000 | 4615 | 68.78 | 0.336 | 0.266 | 164.15 |
| android | Rust JSON | 10000 | 32656 | 1562.55 | 0.348 | 0.304 | 147.48 |
| ios | SQLite | 1000 | 13 | 0.78 | 0.139 | 0.177 | 241.86 |
| ios | SQLite | 10000 | 166 | 0.98 | 0.156 | 0.158 | 246.91 |
| ios | SQLite | 100000 | 1707 | 1.05 | 0.119 | 0.159 | 267.6 |
| ios | Rust JSON | 1000 | 5674 | 70.08 | 0.067 | 0.066 | 269.7 |
| ios | Rust JSON | 10000 | 48402 | 1357.91 | 0.052 | 0.055 | 237.8 |

Both the Pixel 8 Pro API 35 emulator and iPhone 17 Pro iOS 26.5 simulator reached 100,000 SQLite rows in 15,810,560 logical bytes. Both Rust runs completed 228 groups of 100 writes before INDEX_LIMIT in the next group. The exact cutoff is workload dependent. These are single runs with concurrent host activity. The Android run preceded the final outstanding-queue caps and metrics export. The iOS run includes both. Every measured operation was awaited sequentially.

The Node 26.8.2 desktop run also passed 10 reopens at 100k rows and 1,000 replacements followed by 1,000 deletions. Verified each old term, replacement term and invoice code was absent after reopening. Run `node tools/acceptance/stress.mts` to repeat. The acceptance suite exercises rollback of a mixed stale batch and late results after an account switch. Power loss, low-memory hardware and migration from oversized native workspaces remain open.

### T2 SQLite workspace · 15 December 2026

[Release probe samples](../research/e05-store-v2.json) from a disposable Pixel 8 Pro API 35 arm64 emulator and iPhone 17 Pro iOS 26.5 simulator. The same E05 workload ran with `EXPO_PUBLIC_STORAGE_PROBE=1` and `EXPO_PUBLIC_E05_COLD=1`. The reference adapter ran first. Rust made one awaited bridge call and one FULL transaction per document. Writes are cumulative, excluding relaunches. Each stage checked 20 exact and 20 selective keyword lookups before closing. Times are milliseconds. RSS covers the whole app in MB.

| Device | Rows | Writes | Reopen | Cold open | Exact | Keyword | RSS | Cold RSS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| android | 1000 | 1008 | 1.97 | 20.54 | 0.237 | 0.264 | 194.56 | 143.02 |
| android | 10000 | 11287 | 1.84 | 12.68 | 0.217 | 0.324 | 164.23 | 142.72 |
| android | 100000 | 72760 | 1.05 | 2.9 | 0.208 | 0.396 | 169.06 | 147.78 |
| ios | 1000 | 282 | 1.64 | 2.75 | 0.099 | 0.117 | 252.48 | 237.52 |
| ios | 10000 | 2452 | 1.5 | 7.13 | 0.092 | 0.12 | 247.04 | 238.53 |
| ios | 100000 | 27269 | 3.23 | 1.7 | 0.101 | 0.151 | 220.73 | 238.17 |

Reopen uses the same process, comparable to the preceding historical table. Cold open times the first native workspace open in a relaunched app after reading the QA checkpoint. It excludes process startup. OS caches were uncontrolled. Cold RSS was sampled after checking the last invoice. Both backends reached 100k. The previous JSON session stopped around 22.8k. Single runs on shared hardware include concurrent builds and simulator activity. Physical-device latency remains unmeasured for this store.

### T3 typed batches

[Release probe samples](../research/e05-typed-batches.json) use the T2 virtual device profiles, flags and synthetic collection above. Both examples passed all seven native fixture checks and the SQLite comparison fixture. Each Rust call now sends 100 changes in one transaction. Cumulative write time includes generating rows and excludes checkpoint work. Each same-process reopen checked 20 exact and 20 keyword results against expected IDs. Each fresh process checked the final ID through both paths before cold RSS sampling. Times are milliseconds and RSS is whole-process MB.

| Device | Rows | Writes | Reopen | Cold open | Exact | Keyword | RSS | Cold RSS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| android | 1000 | 102 | 1.61 | 48.23 | 0.447 | 0.794 | 196.07 | 155.41 |
| android | 10000 | 1226 | 1.33 | 45.6 | 1.029 | 1.563 | 225.04 | 155.97 |
| android | 100000 | 9069 | 1.9 | 54.03 | 0.345 | 0.557 | 175.05 | 162.2 |
| ios | 1000 | 57 | 2.39 | 3.15 | 0.118 | 0.201 | 255.36 | 237.4 |
| ios | 10000 | 594 | 1.23 | 6.59 | 0.102 | 0.124 | 232.08 | 238.9 |
| ios | 100000 | 8500 | 1.77 | 6.62 | 0.117 | 0.184 | 223.13 | 239.08 |

At 100k, Android write time fell from 72,760 to 9,069 ms (8.0× speedup) and iOS from 27,269 to 8,500 ms (3.2×). Android cold open rose from 2.90 to 54.03 ms and iOS from 1.70 to 6.62 ms. These are single runs with uncontrolled page caches and concurrent host activity. The comparison changes both transport and transaction count, so it cannot isolate the cost of either change. Repeat on physical devices before drawing latency conclusions.

### T2 citation metadata lookup

A preliminary iOS run at 100k took 10.091 ms per exact lookup including the bridge. SQLite built a temporary index when fetching each result's codes. The new persistent reverse index is covered by an EXPLAIN QUERY PLAN regression test against the actual read statement.

On macOS arm64 with Rust 1.100.1, run `cargo bench --locked -p evidence-store --bench store -- read_row`. Each case reads the middle document from the same synthetic collection as the T1 benchmark, with one chunk and one code per document. Criterion used 20 samples, one second of warmup and three seconds of requested measurement. Central estimates and reported intervals follow.

| Documents | Warm read in µs | Interval in µs |
|---:|---:|---:|
| 1,000 | 2.355 | 2.046–2.810 |
| 10,000 | 3.019 | 2.175–4.484 |
| 100,000 | 2.558 | 2.461–2.683 |

## T6 review · memory and scope

16 December 2026, macOS arm64, release. Run `EVIDENCE_LARGE_TILES=1 cargo test --release --locked -p evidence-store --lib load_reserves -- --nocapture`. The test uses in-memory SQLite, 100,000 rows of 384 f32 components and a 90% deletion. These are allocated component bytes, excluding hash tables and process overhead.

| Measurement | Before | After |
| --- | ---: | ---: |
| Loaded component capacity | 201,326,592 | 153,600,000 |
| Capacity after deletion | 201,326,592 | 15,360,000 |
| Load, one run | 77.5 ms | 88.7 ms |

`cargo run --release --locked -p evidence-store --example scope` measured 11 query pairs on 20k synthetic chunks. Median first scan after one edit was 11.50 ms before and 11.67 ms after, versus 1.25 and 1.27 ms warm. After query deduplication, AND search with one and 100 repetitions of “payment” took 21.06 and 21.05 ms in the final run.

The R8 arm64 Release build with the reranker enabled ran the gate probe on a Pixel 8 Pro API 35 emulator. APK 59,537,623 bytes. All 79 cases ran with 35 correct citations, 44 abstentions, no wrong citations, false supports or leaks. Median scoring was 105.8 ms and maximum 218.2 ms. First open took 34.8 s, cached load 1.23 s. Sampled resident memory was 152.4 MB before loading, 530.2 MB loaded, 544.6 MB peak and 214.3 MB after close. The run used the Group B build before later API changes.

## Store semantic check

Historical Snapshot benchmark commands above apply to feature/t6-gate. Use `cargo bench --locked --bench store` for the live implementation. Running the semantic example before and after the port gave 4/53 keyword hits at ranks one and three and 41/53 and 49/53 vector hits. Hybrid changed from 41/53 and 49/53 to 38/53 and 48/53 with the store's OR channel and top-fifty pools. No workspace leaks or stale citations occurred. These are candidate rankings before verification.

## Final Android Release check

Both arm64 builds ran minifyReleaseWithR8. The disabled APK was 26,094,517 bytes with zero ONNX entries. The enabled APK was 59,558,627 bytes. On the API 35 emulator the final clean run returned 35 correct citations and 44 abstentions, with zero wrong citations, false supports or leaks and zero reported score difference. Median scoring was 103.9 ms and maximum 257.2 ms. First open including download took 17.55 s and cached load took 1.12 s. Sampled resident memory was 145.3 MB before load, 549.9 MB loaded, 563.1 MB peak and 232.8 MB after close.

The example gate probe assumes fresh fixture workspaces. Replaying its entire history on top of a previous run returned STALE. The final clean run used fresh playground data on the disposable emulator. Do not clear real workspaces to repeat a benchmark.

## Cached reranker open · 16 December 2026

Release, arm64, ONNX Runtime 1.30.0. On each virtual device, warm the cache with a fully verified open and close. In a temporary build, time ten sequential openReranker calls, closing after each outside the timer. Both paths checked file lengths. Positions 1, 4, 5, 8 and 9 rehashed the two cached files. The others skipped only the digest on a cache hit. New downloads always required SHA-256. The timing variants were discarded. Production retains both digest checks.

| Virtual device | Size only, median | SHA-256, median | Difference |
| --- | ---: | ---: | ---: |
| iPhone 17, iOS 26.5 | 651.5 ms | 761.3 ms | +109.8 ms |
| Pixel 8 Pro, API 35, R8 | 878.2 ms | 1,056.0 ms | +177.9 ms |

Rounded samples in execution order, in ms

- iOS 741, 662, 595, 761, 683, 657, 652, 823, 792, 644.
- Android 1156, 921, 860, 1022, 1022, 861, 878, 1056, 1063, 918.

The first Android run encountered a System UI unresponsive dialog and ranged from 980 to 2,797 ms (medians 1,613 ms size only and 1,260 ms verified). Repeated with iOS shut down and both assets cached before launch. The historical 1.04 s on each device came from separate runs. Use the paired comparison for the cost estimate. No physical device measurements.
