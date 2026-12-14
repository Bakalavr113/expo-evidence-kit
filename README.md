# Expo Evidence Kit

A proposed Expo SDK for answering questions from changing offline documents. Working package name `expo-evidence-kit`. Independent project. A private development module exists. No npm release exists yet.

**First demo** — Ask which terms apply to INV-418. Open the exact passage, switch accounts, replace a policy while offline, restart, then remove it. The same question must produce the current evidence or an explicit refusal. An optional local LLM may summarize the evidence.

## Start in VS Code

Open this directory with File → Open Folder. In a terminal run the following with Python 3.10+ including SQLite FTS5. Keep assertions enabled. No downloads are required.

```sh
python3 tools/probe.py
python3 tools/probe.py --scale
```

The smoke test checks a reference SQL query against synthetic invoices. The scale run creates a temporary database, tests up to 100,000 short records, prints JSON and removes it. These are desktop experiments. The Rust core supports in-memory exact top-K search over one active embedding per document. See the [store tests](rust/crates/evidence-core/tests/store.rs) for usage and [validation](docs/VALIDATION.md) for the Rust and TypeScript comparison. For multi-chunk documents, [evidence snapshots](rust/crates/evidence-core/tests/evidence.rs) support exact search and ranking of external candidates with original UTF-8 citations. Use `Snapshot::hybrid_search` with keyword candidates and a query vector, or `Snapshot::fuse` with two scored candidate pools. Both accept mandatory canonical identifiers and return per-channel ranks. See [the adapter requirements](docs/DECISIONS.md). The [Expo development playground](packages/expo-evidence-kit/README.md) verifies Swift and Kotlin transport. Rust linking is pending.

## Rust core

With Rust and Cargo 1.100.1 (tested), run the following from the repository root. The first test or benchmark run needs registry access for development dependencies.

```sh
cd rust
cargo fmt --all -- --check
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo bench --bench vector -- --warm-up-time 1 --measurement-time 2 --sample-size 50
```

See [progress](docs/PROGRESS.md) and [decisions](docs/DECISIONS.md) for the current scope and numerical contract.

1. [Implementation plan](PLAN.md) — milestones and first tasks
2. [Research](docs/RESEARCH.md) — adoption data, competitors and naming
3. [Architecture](docs/ARCHITECTURE.md) — boundaries, data model and public API
4. [Validation](docs/VALIDATION.md) — test cases and scale measurements
5. [Release plan](docs/RELEASE.md) — GitHub handoff and npm gates

Use synthetic fixtures only. No client code, real invoices, models or signing files belong in this repository. No open-source license has been selected.

## TypeScript acceptance checks

Use Node 22.13.0. The [comparison contract](tools/acceptance/contract.mts) accepts workspace-scoped adapters. The [runner](tools/acceptance/runner.mts) reads fixtures/cases.json directly. Node's experimental SQLite implementation uses temporary files, one per workspace.

```sh
cd tools/acceptance
npm ci --ignore-scripts
npm run check
npm test
```

The desktop reference resolves a single explicit invoice code and returns the current quote. The multilingual questions test identifier extraction only. No embeddings, Rust bridge or inference run here.
