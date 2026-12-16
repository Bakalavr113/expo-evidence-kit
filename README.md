# Expo Evidence Kit

[![Reference checks](https://github.com/Bakalavr113/expo-evidence-kit/actions/workflows/reference.yml/badge.svg)](https://github.com/Bakalavr113/expo-evidence-kit/actions/workflows/reference.yml)

An independent Rust retrieval engine and Expo development module for apps that search changing offline documents.

[Українською · призначення, запуск, архітектура та результати](docs/GUIDE.uk.md)

When invoice `INV-418` changes from 30 days to 14 days, the app should show the new clause, keep another account's terms separate, and stop showing the clause after deletion. The [acceptance suite](fixtures/cases.json) exercises that sequence against a desktop reference, typed Rust workspaces and the Expo SQLite QA adapter.

**Development status** · The example opens a local library. Edit a section, search for `payment` or `Київ`, switch accounts and reopen the app. **Compare** runs a separate exact vector benchmark in Rust and TypeScript. The Expo API can retrieve unverified hybrid candidates using host-supplied embeddings. An optional [on-device reranker](packages/expo-evidence-kit/README.md#verified-answers) decides whether a candidate answers the question. The host supplies embeddings. npm distribution is pending.

| iPhone 17 · Library | Pixel 8 Pro · Search | Pixel 8 Pro · Compare |
|:--:|:--:|:--:|
| <img src="docs/screenshots/ios-library.png" width="245" alt="Editable library with floating glass controls on iOS"> | <img src="docs/screenshots/android-library.png" width="245" alt="Two payment clauses ordered by BM25 on Android"> | <img src="docs/screenshots/android-compare.png" width="245" alt="Ten thousand generated vectors with all top five scores and IDs matched on Android"> |

### Search your own sections

Use the local module in a [native development build](packages/expo-evidence-kit/README.md).

```ts
import { openEvidenceKit } from 'expo-evidence-kit';

const index = await openEvidenceKit({ workspace: 'hotel' });
try {
  await index.upsert({
    id: 'terms', revision: 2, code: 'INV-418', anchor: 'p2',
    text: 'Payment is due in 14 days.',
  });
  const result = await index.lookupCode({ query: 'When is INV-418 due?' });
  console.log(result.status, result.hits[0]?.quote); // supported Payment is due in 14 days.
} finally {
  await index.close();
}
```

Use `await index.lookupCode({ query: 'When is INV-418 due?' })` for one invoice. It extracts a standalone uppercase `INV-` followed by ASCII digits and ignores surrounding prose. Leading zeros matter. Repeated copies of the same code are fine. Missing codes, multiple distinct valid codes or multiple active records with that code return `insufficient_evidence`. Only exact metadata counts. Use `search` for keyword matching. Its hits are `candidates`, related text that nothing has verified. When several active documents share the code, `ambiguousDocuments` gives their number. For purchase orders, switch the example to Purchasing and try `Where is PO-A7?`. See [workspace code patterns](packages/expo-evidence-kit/README.md#code-patterns).

All query words must match. BM25 ranks eligible sections before the result limit. The optional code filter uses exact equality. Each result quotes one complete section and includes the workspace, ID, revision, anchor and UTF-8 byte range. Opening a workspace invalidates the previous handle. SQLite persists revisions, tombstones and FTS5 postings in a separate database per workspace.

The separate [Expo SQLite storage experiment](docs/VALIDATION.md#e05-storage-comparison) indexed 100,000 short synthetic invoices on Android and iOS virtual devices. The library screen uses the Rust SQLite store. On first open it imports an existing v1 JSON workspace and archives the original directory. See the [migration notes](packages/expo-evidence-kit/README.md#storage-and-migration).

[Workspace memory tests](docs/VALIDATION.md#workspace-memory) cover 10,000 short synthetic documents on both mobile simulators. Use [atomic batches](packages/expo-evidence-kit/README.md#batches-and-dates) of up to 100 changes and await each batch. A full queue returns `BUSY`. See [module limits](packages/expo-evidence-kit/README.md#memory-and-unicode).

[![Animated comparison of Rust and TypeScript search on macOS, followed by iOS and Android integration checks](docs/demo/comparison.gif)](https://raw.githubusercontent.com/Bakalavr113/expo-evidence-kit/main/docs/demo/comparison.mp4)

[Watch the original 21-second MP4](https://raw.githubusercontent.com/Bakalavr113/expo-evidence-kit/main/docs/demo/comparison.mp4) · [Data shown in the video](research/vector-scale.json) · [Updated measurements](#exact-top-five-search-on-apple-silicon) · [Run the playground](packages/expo-evidence-kit/README.md)

### Try a cited result locally

```sh
cd rust
cargo run --locked -p evidence-core --example invoice
```

The [Rust example](rust/crates/evidence-core/examples/invoice.rs) uses synthetic keyword hits and vectors. A higher-scoring stale result is discarded. The current Ukrainian clause points to revision 2, section p2, bytes 12..58. The similar code `INV-4180` has no eligible source in this snapshot.

## On-device comparison playground

| [Android screen recording](https://raw.githubusercontent.com/Bakalavr113/expo-evidence-kit/main/docs/demo/mobile.mp4) | [iOS simulator](docs/screenshots/ios-benchmark.png) |
|:--:|:--:|
| <img src="docs/demo/mobile.gif" width="240" alt="Pixel emulator switching from one thousand to ten thousand vectors and comparing both scans"> | <img src="docs/screenshots/ios-benchmark.png" width="240" alt="iPhone simulator with matching top-five IDs and scores"> |

Open **Compare** and choose **1K, 10K, 100K or 250K** vectors in the [playground](packages/expo-evidence-kit/README.md). Each engine searches five queries. Timings appear only when all 25 result IDs and scores agree. The current screen separates median scan latency from total run time, including setup, warmups, transport, merging and frame waits. It also shows JS frame gaps, sampled process memory and the Expo echo round trip.

The [250K Pixel run](docs/screenshots/android-250000.png) processed 250 batches of 1,000 vectors. The video and screenshots above show **debug emulator checks before the scan optimizations**. Recording, run order and simulator load affect results. See the [original runs](research/mobile-debug.json) and [methodology](docs/VALIDATION.md#mobile-comparison).

The [earlier Android release build](docs/screenshots/android-release-250000.png) passed [eight emulator comparisons](docs/VALIDATION.md#android-release-comparison), two per size. At 250K, total time across preparation, warmups, five queries and merging was **0.81–0.85 s for Rust and 12.88–12.96 s for Hermes**. This measures a batched synthetic workload on an emulator. Physical phone latency remains unmeasured.

### Support and configuration changes

A result with `status: 'supported'` carries `reason: 'exact_code'` for an unambiguous exact lookup or `reason: 'verified'` for a citation accepted by the configured gate. Treat `candidates` as unverified. Only submit scores from the configured reranker in candidate order.

Call `await index.changeGate({ reranker, kind: 'score', threshold })` to replace the gate or `await index.changeGate(null)` to disable it. Use `await index.changeEmbeddingModel({ model, dimension })` to switch encoders. A change discards **all** stored vectors, including scheduled revisions, in one transaction and returns the count cleared. Refill them with `missingVectors` and `setVectors` for the relevant dates. Both changes retire issued query IDs. Reopen with the new configuration. A conflicting open fails with `CONFIG_MISMATCH`.

## Architecture

```mermaid
flowchart TD
    A["React Native playground · TypeScript"] --> B["Expo Modules API · AsyncFunction"]
    B --> C["Swift · iOS"]
    B --> D["Kotlin · Android"]
    C --> E["UniFFI · static XCFramework"]
    D --> F["UniFFI · JNA + shared library"]
    E --> G["evidence-ffi"]
    F --> G
    G -->|"cosine similarity"| H["evidence-core · vector math"]
    G -->|"synthetic benchmark batches"| K["evidence-core · exact vector store"]
    K --> H
    A --> L["TypeScript · Hermes reference scan"]
    G -->|"typed workspace"| S["Native workspace · persistent sections and tombstones"]
    S --> T["Keyword postings · exact code filter · BM25"]
    T --> J
    G -. "planned hybrid API" .-> I["evidence-core · snapshot and ranking"]
    I --> H
    I --> J["Scoped citations · document, revision, anchor, UTF-8 byte range"]
```

- **Rust core** stores normalized embeddings and scans exact top-K. The mutable store rejects stale revisions and retains deletion tombstones in memory. Multi-chunk snapshots filter by workspace, revision and canonical codes before reciprocal rank fusion and overlap removal.
- **Native boundary** uses Expo Modules and generated UniFFI bindings. The benchmark generates vectors locally in each engine. Only small ranked lists and measurements return to JavaScript. The planned ranking API keeps corpus-sized data native.
- **Desktop reference** implements the [adapter contract](tools/acceptance/contract.mts) with one SQLite database per workspace. The Ukrainian and Hebrew fixture questions exercise explicit invoice codes. Semantic language quality remains unmeasured.

[Detailed architecture](docs/ARCHITECTURE.md) · [Engineering decisions](docs/DECISIONS.md) · [Progress](docs/PROGRESS.md)

## Try it on iOS or Android

Follow the [native build instructions](packages/expo-evidence-kit/README.md) to generate the Rust libraries and run a development client. Expo Go lacks this custom module.

```ts
import { cosineSimilarity } from 'expo-evidence-kit';

const score = await cosineSimilarity([1, 0, 0], [0.8, 0.6, 0]);
// Approximately 0.8, computed in Rust
```

The [iPhone simulator](docs/screenshots/ios-rust.png) and [Pixel emulator](docs/screenshots/android-rust.png) both returned the expected score and rejected unequal lengths with `ERR_DIMENSION_MISMATCH`.

## Exact top-five search on Apple Silicon

In [three paired runs](research/packed-revisions.json), the packed Rust store reduced 250K median latency from 27.16 ms to 11.13 ms compared with the previous eight-row implementation. All 1,200 ordered top-five lists and scores matched exactly. See the [earlier validation runs](docs/VALIDATION.md#exact-scan-review) for the original baseline.

The table shows a [separate comparison with optimized TypeScript](research/packed-comparison.json). All **400 query runs** returned the same five IDs in order, with absolute score differences at most 1e-10. Each size used the same deterministic set of 100 distinct queries, following five warmups. Latencies are milliseconds per search.

| Synthetic vectors | Rust p50 | Rust p95 | TypeScript / Node p50 | TypeScript / Node p95 |
|---:|---:|---:|---:|---:|
| 1,000 | 0.054 | 0.146 | 0.504 | 0.550 |
| 10,000 | 0.471 | 1.018 | 4.889 | 5.255 |
| 100,000 | 4.577 | 4.963 | 49.875 | 54.306 |
| 250,000 | 11.060 | 11.891 | 130.945 | 146.245 |

At 250,000 vectors the Node median was **11.84×** the Rust median in this run. Both implementations normalize 384-dimensional float32 inputs and use bounded sorted selection. Rust scans contiguous tiles and Node scans an ordered array. The numbers cover warm desktop search and exclude ingestion, embedding generation and the mobile bridge. They cannot predict Hermes or phone latency.

### Reproduce the comparison

Use Rust 1.100.1, Node 22.13.0 and Python 3.10+ on an idle host. The largest corpus alone uses 384 MB of raw vector data, plus containers and runtime overhead.

```sh
python3 tools/compare.py
python3 tools/probe.py --scale
```

The comparison runs optimized Rust and Node sequentially, checks every result and prints JSON. The separate SQLite probe measures identifier and common-word lookup up to 100,000 rows. See [validation](docs/VALIDATION.md) for methodology and limitations.

## Run the tests

Use Node 26.8.2 for the complete acceptance suite. Node 22.13.0 lacks FTS5 in its bundled SQLite and skips the adapter tests. CI requires FTS5. For the separate desktop stress test run `node tools/acceptance/stress.mts` with Node 26.8.2.

```sh
python3 tools/probe.py
(cd tools/acceptance && npm ci --ignore-scripts && npm run check && npm test)
cd rust
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
```

For native wrapper tests and device setup see the [module README](packages/expo-evidence-kit/README.md). For Swift and Kotlin host tests see [binding verification](docs/VALIDATION.md#e04-part-1--binding-smoke-tests).

[E06 comparison](docs/E06.md) covers Rust and SQLite keyword latency, exact filters and react-native-rag workspace persistence.

## Project notes

[Implementation plan](PLAN.md) · [Research](docs/RESEARCH.md) · [Release gates](docs/RELEASE.md) · [Changelog](CHANGELOG.md)

Use synthetic fixtures only. Keep real documents, model weights and signing files outside the repository. Released under the [MIT License](LICENSE). Third-party notices remain in effect, including the Expo template notice and the MPL-2.0 license of UniFFI.
