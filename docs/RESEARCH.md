# Evidence for the product decision

Snapshot taken 14 December 2026. Decision confidence is moderate for demo value and low for commercial demand.

## What already exists

| Alternative | What it covers | What to test before building |
|---|---|---|
| [Software Mansion React Native RAG](https://github.com/software-mansion-labs/react-native-rag) | Modular LLM, embedding, vector store, splitting, hooks, ExecuTorch and OP-SQLite adapters. Private Mind is a public implementation example. | Use its extension points first. Can it handle updated source anchors and account switches with little glue? |
| [Narsil](https://www.npmjs.com/package/@delali/narsil-react-native) | Persistent offline keyword, vector and hybrid retrieval on mobile. | Test filtered recall, durable replacement and native build overhead. Hybrid search alone offers little differentiation. |
| [Expo SQLite](https://docs.expo.dev/versions/latest/sdk/sqlite/) | SQLite, full-text search and optional sqlite-vec builds. | Minimal dependency baseline for small corpora. Test exact IDs separately. |
| [llama.rn](https://github.com/mybigday/llama.rn) and [ExecuTorch](https://github.com/software-mansion/react-native-executorch) | Local model runtimes. | Prefer one compatible runtime in the app. Do not ship two by default. |
| Structured SQLite with a source viewer | Deterministic answers to known fields such as invoice due dates. | Use this alone for structured lookups. Evaluate RAG on prose, paraphrases and multilingual clauses. |

The [E06 host comparison](E06.md) tests MemoryVectorStore with and without application-owned persistence. No head-to-head device evaluation has yet been run. Missing support has not been established. The [public tracker](https://github.com/software-mansion-labs/react-native-rag/issues) had requests around [metadata](https://github.com/software-mansion-labs/react-native-rag/issues/5), [direct vector lookup](https://github.com/software-mansion-labs/react-native-rag/issues/6) and [llama.cpp](https://github.com/software-mansion-labs/react-native-rag/issues/7). On 14 Dec 2026 only one issue was open (#15, a bug), and v0.11.0 documents metadata and direct embedding queries. Treat those requests as resolved leads, not current gaps.

## react-native-rag v0.11.0 in detail

Read on 14 Dec 2026 from the [README](https://github.com/software-mansion-labs/react-native-rag), the [API reference](https://software-mansion-labs.github.io/react-native-rag/) and the package READMEs. The GitHub commit history was rate-limited, so the date of the last commit is unknown. This is a desk review of the documentation. Nothing was run on a device.

**Shape.**
- **Packages.** `react-native-rag` contains the `RAG` class, the `useRAG` hook, `MemoryVectorStore` and five text splitters (default `RecursiveCharacterTextSplitter`, chunkSize 500, overlap 100). `@react-native-rag/executorch` provides `ExecuTorchEmbeddings` and `ExecuTorchLLM`. `@react-native-rag/op-sqlite` provides `OPSQLiteVectorStore`, which requires op-sqlite's `libsql` flag.
- **Interfaces.** `VectorStore`, `Embeddings`, `LLM` and `TextSplitter` are replaceable.
- **`VectorStore` methods:**
  - `add({document?, embedding?, id?, metadata?})`
  - `update({id, ...})`
  - `delete({predicate})`
  - `query({queryText?, queryEmbedding?, nResults?, predicate?})`

**Strengths.**
- Backed by Software Mansion, MIT-licensed, with a shipped reference app (Private Mind).
- An end-to-end pipeline: splitting, on-device embeddings and an LLM, token streaming, `interrupt()` and a React hook.
- Retrieval can be used without an LLM, through `query` with `queryEmbedding`.
- Optional persistence through op-sqlite and libsql, plus arbitrary metadata and update by ID.

**Gaps relative to this project's acceptance suite.** These are inferred from the documentation and need confirmation in E06:

| Requirement | react-native-rag v0.11.0 as documented | Consequence to test |
|---|---|---|
| Workspace isolation before ranking | `predicate` filters "after retrieval" | E06 found that MemoryVectorStore computes similarity for every row and filters before sorting and limiting. Foreign rows do not consume result slots in that implementation. The persistent plugin remains unverified. |
| Exact codes (`INV-418` vs `INV-4180`) | No keyword, BM25 or hybrid search documented | Vector-only retrieval may confuse near-identical identifiers. |
| Revisions, stale and out-of-order writes | No revision concept; delete by `predicate` only, no `deleteById` | The app must enforce ordering and remove stale chunks itself. |
| Citations with source offsets | Not documented. Results expose `id`, `similarity`, document and metadata. | The app must store and validate offsets in metadata. |
| Explicit insufficient evidence | Not documented. An empty result is an empty array, and `generate` still answers. | The app must gate generation itself. |
| Platform floor | Expo SDK 55+, RN 0.83+, New Architecture, iOS 17+, Android minSdk 26 (README says Android 13+) for the ExecuTorch package | Older rugged field devices may be excluded. |
| Search algorithm | Documented as cosine similarity through libsql vector search. Exact or approximate search is not stated. | Recall at a fixed K needs measuring. |

## Where this project could be stronger

These are hypotheses, not findings. Each comes with the test that would disprove it. The aim is to be **the evidence layer**: correctness over changing, multi-tenant documents. It is not a competing RAG framework. Models, splitters, LLM runtimes and community are react-native-rag's strengths, and this project should not compete with them there.

1. **Isolation by construction.** Workspace and revision filtering happens before top-K, and each workspace has its own storage and lock. *Disprove:* react-native-rag with one database per account passes the account-switch cases with less than 30 lines of glue.
2. **Identifier-aware retrieval.** Byte-exact codes act as a hard filter, with BM25 alongside vectors (after REVIEW-ISSUES R01 and R02). Field service, procurement and maintenance queries often consist mostly of part numbers, SKUs or clause IDs. *Disprove:* vector-only retrieval returns `INV-418` and never `INV-4180` across the fixture set and a 1,000-code synthetic set.
3. **Revision sync contract.** Idempotent, ordered apply with tombstones lets a server ship revision bundles that devices apply in any order after reconnecting. This is the natural paid component: server-side ingestion, signed bundles and an audit of which revision a user saw. *Disprove:* interviews show that teams already get this from their sync layer (PowerSync, Couchbase, a custom service).
4. **Abstain instead of answering.** `InsufficientEvidence` with an exclusion trace ("revision 1 superseded, workspace B excluded") gates generation. *Disprove:* on a deletion and correction set, a react-native-rag app with a similarity threshold abstains just as reliably.
5. **Verifiable citations.** Anchor plus UTF-8 byte range, checked at ingestion, lets the UI highlight the exact clause and an auditor reproduce it. *Disprove:* developer interviews rank whole-chunk display as sufficient.
6. **A lower platform floor for retrieval-only use.** The Rust core needs no model runtime. If the Expo module supports older iOS and Android versions than ExecuTorch, ageing rugged devices stay in scope. *Disprove:* measure the module's actual minimum OS and check whether target customers' fleets fall below iOS 17 or Android 13.
7. **Multilingual lexical quality** for Ukrainian and Hebrew (normalization, inflection and prefixes), where English-first tools are weakest. *Disprove:* embedding-only recall matches lexical-plus-vector recall on the multilingual fixtures.

**Integration rather than replacement.** Expose the engine as a react-native-rag `VectorStore` implementation or a post-retrieval filter. Teams then keep their LLM and embedding setup and add the evidence guarantees. This turns the largest competitor into a distribution channel. E06 should measure both setups: plain react-native-rag, and react-native-rag with this engine as its store.

## Registry evidence

[Daily downloads](../research/downloads.csv) covers eight packages × 180 days, ending 13 Dec 2026. Re-run python3 tools/research.py from the repository root with curl and internet access to replace the CSV. Example [npm API request](https://api.npmjs.org/downloads/range/2026-06-17:2026-12-13/react-native-rag).

Each column is a consecutive 30-day total. Dates are inclusive end dates.

| Package | Jul 16 | Aug 15 | Sep 14 | Oct 14 | Nov 13 | Dec 13 |
|---|---:|---:|---:|---:|---:|---:|
| react-native-rag | 830 | 1438 | 1764 | 1435 | 4544 | 1484 |
| @react-native-rag/executorch | 727 | 1162 | 945 | 541 | 707 | 554 |
| @react-native-rag/op-sqlite | 345 | 1016 | 891 | 542 | 567 | 655 |
| llama.rn | 62966 | 96169 | 102306 | 150218 | 218512 | 245582 |
| react-native-executorch | 31854 | 51601 | 69848 | 66849 | 81457 | 84574 |
| onnxruntime-react-native | 62990 | 78773 | 99712 | 134111 | 190777 | 233115 |
| @op-engineering/op-sqlite | 440244 | 553453 | 1602444 | 3719892 | 3458468 | 2756406 |
| expo-sqlite | 2786483 | 3734112 | 5120032 | 7459209 | 11013488 | 14621961 |

The direct RAG package finished near its October window after a temporary surge. It fell 67% in the last window while llama.rn grew 12%. The figures count downloads, including CI, dependencies and repeat installs. Package audiences overlap. They neither identify unique apps nor tell us how many teams want RAG. Do not sum them into a market estimate.

Screened the top 250 [npm registry search](https://registry.npmjs.org/-/v1/search?size=250&text=react%20native%20rag) results each for “react native rag”, “expo rag” and “react native vector search”. 750 hits yielded 524 distinct packages. A case-insensitive screen for whole word RAG, vector store/database/search, semantic search, embeddings or retrieval-augmented in name plus first 220 description characters flagged 23. [Screening ledger](../research/screen.csv). Includes server tools, misses some packages and depends on registry ranking. The table above is a curated comparison.

## Names

Direct registry GETs returned 404 for expo-evidence-kit, expo-local-rag, expo-rag, expo-pocket-index, expo-retrieval and expo-local-search. [GitHub repository name search](https://api.github.com/search/repositories?q=expo-evidence-kit+in:name) returned zero for the preferred name. These checks do not reserve a name or establish rights.

- **expo-evidence-kit** fits versioned citations and retrieval with optional generation. Use “Independent SDK for Expo” in the description.
- **expo-local-rag** is easy to search, close to react-native-rag and implies generation is required.
- **expo-pocket-index** fits a retrieval-only fallback but hides the evidence feature.

Before publishing check npm again, npm similarity restrictions, GitHub owner, brand conflicts and distribution rights. Prefer an owned npm scope on collision.

## Demand experiment

Recruit five mobile developers who have shipped search in field service, procurement or offline support. Ask for their last failed query, corpus size, revision rate, languages and a sanitized example. Watch two integrate the baseline and prototype in alternating order. Time to first correct cited answer, extra glue and stale results matter. Record negative feedback. No customer interviews or purchase commitments have been collected.
