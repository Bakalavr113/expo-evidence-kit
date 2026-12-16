# Expo Evidence Kit · native development

Private development package. The Expo Modules API exposes persistent keyword search, a bounded synthetic vector benchmark, a text probe and Rust cosine similarity through Swift and Kotlin. Full evidence ranking is still standalone. Released under the MIT License (see the repository root). The Expo template notice is preserved in EXPO-TEMPLATE-LICENSE.

With the default pattern, use `await index.lookupCode({ query: 'When is INV-418 due?' })` for one invoice. It extracts a standalone uppercase `INV-` followed by ASCII digits and ignores surrounding prose. Leading zeros matter. Repeated copies of the same code are fine. Missing codes, multiple distinct valid codes or multiple active records with that code return `insufficient_evidence`. Only exact metadata counts. Use `search` for keyword matching.

## Build locally

From the repository root, generate native artifacts first. Install the Rust targets for the requested platforms and use cargo-ndk for Android as described in [validation](../../docs/VALIDATION.md). Re-run after Rust API or implementation changes. Generated binaries and bindings are ignored by Git.

```sh
export ANDROID_NDK_HOME="$HOME/Library/Android/sdk/ndk/27.1.12297006"
tools/build-mobile.sh all
cd packages/expo-evidence-kit
```

Use `ios` or `android` instead of `all` for a single platform. The included Android ABIs are arm64-v8a, armeabi-v7a and x86_64. The iOS XCFramework includes arm64 device and arm64/x86_64 simulator slices.

From this folder with Node 22.13.0, Xcode and CocoaPods for iOS or Java 21 and the Android SDK for Android, run the following. The package prepare script compiles the TypeScript entry point. The example references the parent package via a local file dependency.

```sh
npm ci
npm run lint
CI=1 npm test -- --runInBand --watchman=false
cd example
npm ci
npm run check
npm run ios
# Or, on Android
npm run android
```

The first native run generates the example platform projects. Use a development build for this custom module. Rebuild after changing Swift or Kotlin. Run `npm run build` in the parent package to watch TypeScript changes during development.

### Support and configuration changes

A result with `status: 'supported'` carries `reason: 'exact_code'` for an unambiguous exact lookup or `reason: 'verified'` for a citation accepted by the configured gate. Treat `candidates` as unverified. Only submit scores from the configured reranker in candidate order.

Call `await index.changeGate({ reranker, kind: 'score', threshold })` to replace the gate or `await index.changeGate(null)` to disable it. Use `await index.changeEmbeddingModel({ model, dimension })` to switch encoders. A change discards **all** stored vectors, including scheduled revisions, in one transaction and returns the count cleared. Refill them with `missingVectors` and `setVectors` for the relevant dates. Both changes retire issued query IDs. Reopen with the new configuration. A conflicting open fails with `CONFIG_MISMATCH`.

## Benchmark playground

The example opens an editable offline library. Choose **Compare** to start a 10K comparison. Pick a size to start a new run or tap **Run again** to reverse the engine order. Set `EXPO_PUBLIC_BENCH_SIZE` to 1000, 10000, 100000 or 250000 before starting Metro to change the initial size. **Stop** and backgrounding request cancellation between batches. The TypeScript reference intentionally runs on the JS thread and may briefly delay touches.

The dashboard verifies five ordered top-five lists before showing metrics. Median scan reports one query across all batches. Total run time includes building every batch, warmups, all five queries, native dispatch, progress updates, merging and frame waits. See [methodology](../../docs/VALIDATION.md#mobile-comparison) and the [original debug video](../../docs/demo/mobile.mp4). The benchmark API is a synthetic workload and does not index user documents.

The Android library includes [R8 consumer rules](android/consumer-rules.pro) for JNA and UniFFI. After a successful Android development build, test the optimized app on a local arm64 emulator with the following commands from the example directory. This uses the generated example's debug signing configuration for local testing.

```sh
cd android
NODE_ENV=production ./gradlew :app:assembleRelease -PreactNativeArchitectures=arm64-v8a
adb install -r app/build/outputs/apk/release/app-release.apk
adb shell am start -W -n dev.evidencekit.playground/.MainActivity
```

## Diagnostic

```ts
import { cosineSimilarity, probeAsync } from 'expo-evidence-kit/diagnostics';

const score = await cosineSimilarity([1, 0, 0], [0.8, 0.6, 0]);
const result = await probeAsync('INV-418 · Київ · שלום · 🧾');
```

The playground checks the returned platform against React Native and compares the echoed text exactly. It verifies cosine similarity and the dimension mismatch rejection before every benchmark. Jest tests cover the JS wrapper with a mock. Device checks exercise module discovery, native dispatch and serialization.

## Native library

[Working example](../../README.md#search-your-own-sections) · [TypeScript contract](src/search.ts)

Use one active workspace per module. Calling `openEvidenceKit` switches workspaces. `close()` releases the native index and file lock. An AbortSignal prevents queued searches and suppresses late replies. An active synchronous native scan runs to completion. The host chooses the authorized workspace.

Each document contains one anchored section. Upserts and removals require a nonnegative safe integer revision. A repeated identical write is a no-op, conflicting payloads at the same revision fail with CONFLICT and older revisions fail with STALE. Delete with `await index.remove({ id: 'terms', revision: 3 })`. A later write needs a higher revision.

Workspace and document IDs are limited to 96 UTF-8 bytes each. The section limit is 16 KiB, anchor and code limits are 128 bytes each, the query limit is 1 KiB and result limits range from 1 to 25. Use an empty query with an explicit code for exact lookup. Empty unrestricted queries return insufficient evidence. No stemming or model is required. The demo keeps four editable synthetic documents in Hotel and Restaurant and two in Purchasing. The Compare screen benchmarks generated vectors separately.

## Code patterns

Omitting `codePattern` keeps the default `INV-` plus ASCII digits. An empty prefix fails with `INVALID_CODE_PREFIX`. A prefix can contain ASCII letters, digits, hyphens and underscores. The body must contain one or more ASCII digits (`digits`) or letters and digits (`alphanumeric`, also accepted as `alnum`). Exact lookup preserves case and leading zeros.

```ts
const codePattern = { prefix: 'PO-', body: 'alphanumeric' } as const;
const orders = await openEvidenceKit({ workspace: 'orders', codePattern });
try {
  await orders.upsert({ id: 'delivery', revision: 1, code: 'PO-A7', text: 'Pickup on Tuesday.' });
  const result = await orders.lookupCode({ query: 'Where is PO-A7?' });
  console.log(result.status);
} finally {
  await orders.close();
}
```

To migrate an existing invoice workspace, open it with its current settings and call `const removed = await index.changeCodePattern(codePattern)`. This removes every incompatible code posting, including those on historical revisions. It returns the number removed and preserves the documents and their vectors. Reopen with the new pattern. A mismatched configuration fails with `CONFIG_MISMATCH`. An invalid workspace name returns `INVALID_WORKSPACE`. Changing back does not restore discarded codes. Supply them again with a higher revision.

Switch the example from Hotel to Restaurant to Purchasing. Try `PO-A7` or `Where is PO-127?`. Only the demo accepts mixed-case prefixes. For a repeatable native check, set `EXPO_PUBLIC_CODE_PROBE=1` when bundling a fresh Release example on a disposable device. Clear the variable and rebundle for normal use.

## Batches and dates

```ts
await index.apply([
  { type: 'upsert', id: 'terms', revision: 2, text: 'Payment due in 14 days.',
    code: 'INV-418', effectiveFrom: '2026-02-01' },
  { type: 'remove', id: 'old', revision: 3 },
]);
const result = await index.search({ query: 'payment', asOf: '2026-02-01' });
```

Each call sends up to 100 changes in one native call and one SQLite transaction. Larger batches fail with `INVALID_REQUEST`. A failure rolls back the entire batch. For validation, stale revision and conflict errors, `EvidenceError.index` identifies the zero-based change. Single `upsert` and `remove` calls use the same path.

Use YYYY-MM-DD for optional `effectiveFrom` on writes and `asOf` on search or exact lookup. The highest eligible revision wins, including deletions. Omitting `asOf` selects only undated revisions. Pass the date to `read(id, asOf)` as well, otherwise a document whose only revision is dated reads as `null`.

A refused exact lookup reports `excludedDeleted` and `excludedSuperseded`, so the app can say that a source existed but is no longer current. Keyword search leaves both undefined because it does not count them.

A write that would hide a revision scheduled for a later date fails with `SCHEDULED_CONFLICT`. Give the correction its own `effectiveFrom`, resend the scheduled change with a higher revision, or cancel it on purpose:

```ts
await index.remove({ id: 'terms', revision: 4 }, { supersedeScheduled: true });
```

When several active documents share a code, `lookupCode` refuses to choose and reports their number in `ambiguousDocuments`.

## What each status means

| Status | Returned by | Show it as |
| :--- | :--- | :--- |
| `supported` | `lookupCode` or `hybrid` with one exact code, or an accepted `verify` | The answer, with its citation |
| `candidates` | `search`, `hybrid` | Related text that nothing has verified |
| `insufficient_evidence` | Any of them | No current source |

Keyword `search` never returns `supported`, with or without a `code` filter.

## Hybrid candidates

Open with `embedding: { model, dimension }` and keep those values fixed on reopen. The host supplies the embedder. Use the same model for passages and queries. Rust normalizes vectors. Backfill at most 100 chunks per call and repeat until the list is empty. Use the target date to include scheduled changes.

```ts
const chunks = await index.missingVectors(32, asOf);
const updates = await Promise.all(chunks.map(async chunk => ({
  ...chunk, vector: await embedPassage(chunk.quote),
})));
await index.setVectors(updates);
const result = await index.hybrid({ query, vector: await embedQuery(query), asOf });
```

Omit `vector` for OR keyword candidates. Use `wait: false` to receive `BUSY` while the vector index loads. An unambiguous exact code can still return a supported citation. Otherwise inspect `keywordRank` and `semanticRank` on up to five candidates. Keep the existing `search` method for AND keyword search.

## Verified answers

A cross-encoder reads the question with each candidate and scores how well it answers. The workspace gate turns those scores into one supported citation or a refusal. The bundled settings gave no false support and no wrong citation on the [synthetic fixture](../../docs/VALIDATION.md#t6-answerability-gate). That is not a guarantee for your documents, so calibrate on your own questions.

```ts
import { compactReranker, openEvidenceKit, openReranker } from 'expo-evidence-kit';

const index = await openEvidenceKit({ workspace, embedding, gate: compactReranker.gate });
const reranker = await openReranker({ onProgress: setProgress });
let result = await index.hybrid({ query, vector: await embedQuery(query) });
if (result.status === 'candidates') {
  const scores = await reranker.score(query, result.hits.map((hit) => hit.quote));
  result = await index.verify(result.queryId, scores);
}
```

ONNX Runtime is linked only on request. Add the config plugin to `app.json`, run `npx expo prebuild` and rebuild:

```json
{ "plugins": [["expo-evidence-kit", { "reranker": true }]] }
```

Without it `rerankerAvailable()` is false and `openReranker` fails with `RERANKER_UNAVAILABLE`. You can also score with any other runtime and pass the numbers to `verify`.

- **Download.** The first call fetches 303 MB over HTTPS into the app cache and checks both SHA-256 sums. The system may clear the cache. Ask before using mobile data. An interrupted download starts again.
- **Memory.** Loading added about 545 MB on an iPhone 14 Pro. Call `close()` when the user leaves the feature. One model is open at a time, and opening another retires the first. The system can end the app on phones with less memory.
- **Gate.** The first open with a `gate` stores it. A different reranker, kind or threshold then fails with `CONFIG_MISMATCH`, because a threshold is valid for one model only. Without a gate `verify` returns the candidates unchanged.
- **Limits.** A question and passage share 384 tokens. Longer passages are cut, so keep sections short. A very long question fails with `INVALID_QUERY`.
- **Expiry.** A write, another workspace or 32 newer searches retire a `queryId`, and `verify` fails with `CLOSED`. Search again.

The model is [multilingual-reranker-small](https://huggingface.co/Horizon-Labs/multilingual-reranker-small), Apache-2.0. Ship its licence and notice with your app if you distribute the files.

## Storage and migration

The native module uses an unencrypted SQLite database per workspace in `evidence-v2`. Keep sensitive data out of the demo. Choose the Ukrainian analyzer at first open and use the same setting on every reopen. Omit the code for documents without a matching identifier.

On first open, a v1 workspace is imported in one transaction. Each active section becomes one chunk. Deleted rows retain their revision. A nonempty code outside the configured pattern is omitted while its text stays searchable. Call `await index.migrationSkippedCodes()` for the persisted number of affected rows. The original directory is renamed to `<hex>.migrated-v1` and kept. A corrupt row aborts the import. Repair the source before retrying. The separate Expo SQLite experiment is outside the v1 JSON migration.

## Erasing data and backups

Replaced and deleted text is removed from the database, but the write-ahead log can keep it until the workspace closes. `await index.compact('2026-12-16')` erases everything that cannot be in force on or after that date, including revision history, and empties the log. Later queries for earlier dates fail with `HISTORY_COMPACTED`. `await index.deleteV1Archive()` deletes the original v1 files once you no longer need them.

The database is not encrypted by this library. It relies on the app sandbox and the device's own storage encryption. Backups are the host app's decision: on Android set `"allowBackup": false` in app.json or exclude `evidence-v2` and `evidence-v1` from backup rules. On iOS the files are in Application Support, which iCloud and computer backups include by default. Copies in existing backups are not erased by `compact`.

## Memory and Unicode

Keyword search treats ', ’ and ʼ as the same apostrophe. Enable the optional Ukrainian day-form analyzer with `openEvidenceKit({ workspace: 'hotel', ukrainian: true })`. It matches днів with дні. NFKC and lowercase apply by default to free text. Exact metadata filters and quoted text preserve original bytes.

Await writes sequentially or use a small bounded pool. At 32 pending submissions the wrapper rejects new work with BUSY. Close remains available. The previous in-memory admission budget is obsolete. A rejected write leaves the previous revision intact.

On a disposable simulator set EXPO_PUBLIC_MEMORY_PROBE=1 before bundling a fresh Release build. The diagnostic replaces the library screen and writes 10,000 synthetic sections to the reserved __synthetic_memory_v1 workspace. Use a fresh app container each time. It runs 150 queries and prints stage samples with the Evidence memory prefix. Unset the variable and force a new JS bundle to restore normal operation.

## E05 storage QA

The [adapter](example/sqliteAdapter.ts) is scoped to the invoice comparison. Use a clean disposable simulator or emulator. After installing example dependencies, run CocoaPods installation in example/ios and rebuild the native app. Set `EXPO_PUBLIC_STORAGE_PROBE=1` when bundling a Release build. Ensure Metro rebundles when changing the flag. The [probe](example/storageProbe.ts) runs the repository fixture on both backends, then uses 100 rows per call to grow the same synthetic collection on each backend. Never run this workload against user files.

For process-cold opens also set `EXPO_PUBLIC_E05_COLD=1`. At each `relaunch` checkpoint (1k, 10k, 100k), terminate and relaunch the app without clearing storage. The next process times its first native workspace open and resumes the run. The OS page cache is uncontrolled. Read the last report row after `done`.

Look for E05 log entries or open the finished app's Documents/SQLite/e05-report.db on the iOS simulator and read `SELECT samples FROM report`. Each line is a JSON object. Use a fresh install for repeats. Unset the variable and rebuild the bundle for normal use. See [measurements](../../docs/VALIDATION.md#e05-storage-comparison).
