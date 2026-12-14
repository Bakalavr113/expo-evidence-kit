# Expo Evidence Kit

[![Reference checks](https://github.com/StasReeco/expo-evidence-kit/actions/workflows/reference.yml/badge.svg)](https://github.com/StasReeco/expo-evidence-kit/actions/workflows/reference.yml)

An independent Rust retrieval engine and Expo development module for apps that search changing offline documents.

When invoice `INV-418` changes from 30 days to 14 days, the app should show the new clause, keep another account's terms separate, and stop showing the clause after deletion. The [acceptance suite](fixtures/cases.json) exercises that sequence against a desktop SQLite reference.

**Development status** · The iOS and Android playground compares exact top-five search in Rust and TypeScript on the same synthetic data. Hybrid ranking and citations run in the standalone Rust core. The full retrieval API, model inference and npm distribution are still pending.

[![Animated comparison of Rust and TypeScript search on macOS, followed by iOS and Android integration checks](docs/demo/comparison.gif)](https://raw.githubusercontent.com/StasReeco/expo-evidence-kit/main/docs/demo/comparison.mp4)

[Watch the 21-second MP4](https://raw.githubusercontent.com/StasReeco/expo-evidence-kit/main/docs/demo/comparison.mp4) · [Benchmark data](research/vector-scale.json) · [Run the playground](packages/expo-evidence-kit/README.md)

## On-device comparison playground

| [Android screen recording](https://raw.githubusercontent.com/StasReeco/expo-evidence-kit/main/docs/demo/mobile.mp4) | [iOS simulator](docs/screenshots/ios-benchmark.png) |
|:--:|:--:|
| <img src="docs/demo/mobile.gif" width="240" alt="Pixel emulator switching from one thousand to ten thousand vectors and comparing both scans"> | <img src="docs/screenshots/ios-benchmark.png" width="240" alt="iPhone simulator with matching top-five IDs and scores"> |

Choose **1K, 10K, 100K or 250K** vectors in the [playground](packages/expo-evidence-kit/README.md). Each engine searches five queries. Timings appear only when all 25 result IDs and scores agree. The screen also shows JS frame gaps, sampled process memory and the Expo echo round trip.

The [250K Pixel run](docs/screenshots/android-250000.png) processed 250 batches of 1,000 vectors. These are **debug emulator checks** with optimized Rust. Recording, run order and simulator load affect results. Use the [raw mobile runs](research/mobile-debug.json) and [methodology](docs/VALIDATION.md#mobile-comparison) to interpret them separately from the desktop benchmark.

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
    G -. "planned ranking API" .-> I["evidence-core · snapshot and ranking"]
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

All **400 query runs** returned the same five IDs in order, with absolute score differences at most 1e-10. Each size used the same deterministic set of 100 distinct queries, following five warmups. Latencies are milliseconds per search.

| Synthetic vectors | Rust p50 | Rust p95 | TypeScript / Node p50 | TypeScript / Node p95 |
|---:|---:|---:|---:|---:|
| 1,000 | 0.29 | 0.31 | 0.60 | 0.64 |
| 10,000 | 2.91 | 2.98 | 6.14 | 6.36 |
| 100,000 | 29.19 | 30.98 | 61.13 | 66.23 |
| 250,000 | 73.38 | 74.59 | 152.19 | 163.25 |

At 250,000 vectors the Node median was **2.07×** the Rust median in this run. Both implementations normalize 384-dimensional float32 inputs and use bounded sorted selection. Rust scans an ordered map and Node scans an ordered array. The numbers cover warm desktop search and exclude ingestion, embedding generation and the mobile bridge. They cannot predict Hermes or phone latency.

### Reproduce the comparison

Use Rust 1.100.1, Node 22.13.0 and Python 3.10+ on an idle host. The largest corpus alone uses 384 MB of raw vector data, plus containers and runtime overhead.

```sh
python3 tools/compare.py
python3 tools/probe.py --scale
```

The comparison runs optimized Rust and Node sequentially, checks every result and prints JSON. The separate SQLite probe measures identifier and common-word lookup up to 100,000 rows. See [validation](docs/VALIDATION.md) for methodology and limitations.

## Run the tests

```sh
python3 tools/probe.py
(cd tools/acceptance && npm ci --ignore-scripts && npm run check && npm test)
cd rust
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
```

For native wrapper tests and device setup see the [module README](packages/expo-evidence-kit/README.md). For Swift and Kotlin host tests see [binding verification](docs/VALIDATION.md#e04-part-1--binding-smoke-tests).

## Project notes

[Implementation plan](PLAN.md) · [Research](docs/RESEARCH.md) · [Release gates](docs/RELEASE.md) · [Changelog](CHANGELOG.md)

Use synthetic fixtures only. Keep real documents, model weights and signing files outside the repository. No project license has been selected. Third-party notices remain in effect.
