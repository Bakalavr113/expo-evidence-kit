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

No head-to-head device evaluation has yet been run. Missing support has not been established. The [public tracker](https://github.com/software-mansion-labs/react-native-rag/issues) contains requests around [metadata](https://github.com/software-mansion-labs/react-native-rag/issues/5), [direct vector lookup](https://github.com/software-mansion-labs/react-native-rag/issues/6) and [llama.cpp](https://github.com/software-mansion-labs/react-native-rag/issues/7). Historical requests are leads for interviews, not proof of current gaps.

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
