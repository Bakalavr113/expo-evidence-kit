# Expo Evidence Kit

Read README.md, PLAN.md, docs/ and the relevant synthetic fixtures and reference tools before changes. Preserve research and existing work. Track milestones, environment, checks, limitations and next steps in docs/PROGRESS.md. Record trade-offs in docs/DECISIONS.md and maintain CHANGELOG.md.

Build incrementally under rust/crates/evidence-core. Keep the core safe, independent of React Native, offline and testable. Prefer borrowed inputs, explicit typed errors and minimal dependencies. Start with exact search. Measure before adding SIMD, parallelism, quantization or approximate indexes. Compare equivalent synthetic workloads with TypeScript at 384 dimensions and 1k, 10k and 100k vectors when search exists.

Scope by workspace and active revision before ranking. Preserve source anchors, deterministic ordering and explicit insufficient evidence. Keep keyword search model-free and embeddings and generation replaceable. Keep native work off the UI thread and bulk vectors out of JS. Use Expo Modules, Swift/Kotlin and UniFFI when introducing bindings.

For R12–R17 follow docs/DESIGN-R12-R17.md and the task briefs in docs/CODEX-TASKS.md. Acceptance tests in rust/crates/evidence-store/tests are ignored per task; remove an ignore only when the test passes unchanged. Eligibility (workspace, revision, deletion, effective date) is decided before ranking and never by a model. Semantic and answerability tools live in tools/semantic; model weights download into its node_modules and are never committed. Physical device runs use tools/device-bench.

From rust/ run cargo fmt --all, cargo test --workspace and cargo clippy --workspace --all-targets -- -D warnings and cargo run --locked --release -p evidence-store --example semantic, which fails on any leak or ineligible citation. Add edge tests and Criterion benchmarks where appropriate. Verify mobile targets when available. Explain Rust concepts to a TypeScript developer and summarize changed files, checks, measured results, limitations and next steps.

Use feature branches and conventional commits. Never print secrets or commit real data, credentials, signing files or model weights. Require explicit authorization for force pushes, visibility changes, releases and npm publication.
