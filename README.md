# Expo Evidence Kit

A proposed Expo SDK for answering questions from changing offline documents. Working package name `expo-evidence-kit`. Independent project. No SDK or npm release exists yet.

**First demo** — Ask which terms apply to INV-418. Open the exact passage, switch accounts, replace a policy while offline, restart, then remove it. The same question must produce the current evidence or an explicit refusal. An optional local LLM may summarize the evidence.

## Start in VS Code

Open this directory with File → Open Folder. In a terminal run the following with Python 3.10+ including SQLite FTS5. Keep assertions enabled. No downloads are required.

```sh
python3 tools/probe.py
python3 tools/probe.py --scale
```

The smoke test checks a reference SQL query against synthetic invoices. The scale run creates a temporary database, tests up to 100,000 short records, prints JSON and removes it. These are desktop experiments. Rust and mobile implementation start at task E01.

1. [Implementation plan](PLAN.md) — milestones and first tasks
2. [Research](docs/RESEARCH.md) — adoption data, competitors and naming
3. [Architecture](docs/ARCHITECTURE.md) — boundaries, data model and public API
4. [Validation](docs/VALIDATION.md) — test cases and scale measurements
5. [Release plan](docs/RELEASE.md) — GitHub handoff and npm gates

Use synthetic fixtures only. No client code, real invoices, models or signing files belong in this repository. No open-source license has been selected.
