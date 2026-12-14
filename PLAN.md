# Offline RAG SDK · implementation plan

Decision on 14 Dec 2026 — fund a two-week technical demo. Decide on the full SDK after measuring it. See [research](docs/RESEARCH.md) and [architecture](docs/ARCHITECTURE.md).

## One user and one outcome

A mobile engineer maintains an offline field or procurement app. Their users work with frequently revised policies, product codes and multilingual text. Every answer must open the current supporting text in the right workspace. When support disappears, the app must say so. Measure the engineering effort saved against an existing library.

## First sprint · about 25–35 hours

| ID | Work in order | Done when |
|---|---|---|
| E01 | Run the Python smoke test. Copy the cases in fixtures/cases.json into a test runner. Define the common adapter contract in TypeScript. | Every result compares workspace, expected document, revision, quote and status. |
| E02 | Create a standalone Expo module under packages using npx create-expo-module@latest expo-evidence-kit. Keep the generated example app. Pin Node, Expo, RN, Xcode, NDK and Rust versions in the first build log. | A dev build runs on iOS and Android, with versions recorded. |
| E03 | Extend the vector foundation in rust/crates/evidence-core. Implement a pure function that collapses duplicate hits and rejects inactive revisions. Write cargo tests first. | Same fixture input always yields the same ordering. No live DB dependency. |
| E04 | Use UniFFI for generated Swift and Kotlin bindings. Link an iOS XCFramework and Android arm64 shared library. Expose an asynchronous rank call in Expo. | A local release build returns the same IDs as Rust tests on both phones. |
| E05 | Implement one reference adapter using Expo SQLite FTS5 and an indexed exact code column. Store documents per workspace. | Repeating a write produces no duplicates. All exact lookup cases pass after restart. |
| E06 | Compare React Native RAG or Narsil on identical fixtures with the same filtering and embedding provider where supported. Record unsupported features explicitly. | Publish a result sheet with setup time, custom glue, failures and latency by query class. |
| E07 | Build the source viewer, revision switch and no-evidence state. Test in airplane mode after setup. | A 60-second screen recording shows one correction, one account switch and one missing source. |

Prerequisites for E02–E04 include a Mac with Xcode, Android Studio and SDK/NDK, Rust via rustup, cargo-ndk and a development client. Begin with arm64 physical phones. Add simulator and emulator targets before beta. See [Expo scaffolding](https://docs.expo.dev/more/create-expo-module/) and [UniFFI](https://github.com/mozilla/uniffi-rs). Keep bindings and generator pinned together.

## Go or stop

For a portfolio project, ship the comparison even if an existing library wins. For a standalone npm SDK, require two independent developer trials and one repeatable advantage. Suggested gate — at least 30% less integration time for the same acceptance suite or a reproducible correctness gap the baseline needs custom code to close. Never trade account isolation for speed. If existing adapters pass with little integration work, release the fixtures and a thin adapter. If they fail, document the failure and implement only the missing layer.

## Subsequent work · estimates at 15–20 hours per week

| Sprint | Dependencies | Deliverable and exit test |
|---|---|---|
| Weeks 3–4 | E06, decision recorded | Semantic retrieval. Compare tokenizer and normalized embeddings with a pinned reference. Run English, Ukrainian and Hebrew queries against the same passages. |
| Week 5 | Semantic parity | Combine keyword and vector candidates, compare rankings against each baseline, add duplicate suppression, cancellation and crash recovery. |
| Weeks 6–7 | Reliable retrieval | Optional local generation, context budget, validated citations, streaming cancellation. Re-run queries without network or model. |
| Weeks 8–9 | Device gates | Profile memory, app size and cold start. Install the packed module into a fresh Expo app. Record the demo and publish the evaluation before tagging a beta. |

Scope excludes OCR, PDF layout inference, web, backend synchronization, analytics, training and approximate vector indexes. Accept extracted text with optional page anchors so an OCR app can integrate immediately. Revisit these only when measurements justify them.

## Demo script

1. Show airplane mode and the two synthetic accounts.
2. Search INV-418 and tap the quoted 30-day clause.
3. Install revision 2 with 14-day terms. Restart and repeat in Ukrainian once semantic search ships.
4. Switch accounts and show the independent 90-day terms.
5. Return, delete the policy and ask again. Display “No current source” and the trace of excluded revisions.
6. Show the benchmark panel with device, corpus size, retrieval mode and p95.

Track releases in [RELEASE.md](docs/RELEASE.md). Record test outcomes using [VALIDATION.md](docs/VALIDATION.md).
