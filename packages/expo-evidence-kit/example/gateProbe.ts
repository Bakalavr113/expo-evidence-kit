import {
  compactReranker,
  openEvidenceKit,
  openReranker,
  type Change,
  type EvidenceIndex,
} from 'expo-evidence-kit';
import { residentMB } from 'expo-evidence-kit/diagnostics';
import { openDatabaseAsync } from 'expo-sqlite';

import { median } from './benchmark';
import recorded from '../../../fixtures/semantic-scores.json';
import vectors from '../../../fixtures/semantic-vectors.json';
import fixture from '../../../fixtures/semantic.json';

type Entry = {
  workspace: string;
  id: string;
  revision: number;
  text?: string;
  effective_from?: string;
  deleted?: boolean;
};
const history = fixture.history as Entry[];
const passages = vectors.passages as Record<string, number[]>;

// Seed one workspace from the fixture, then backfill the recorded passage embeddings.
async function seed(db: EvidenceIndex, workspace: string) {
  for (const entry of history.filter((e) => e.workspace === workspace)) {
    const { id, revision, text, effective_from: effectiveFrom } = entry;
    const base = { id, revision, effectiveFrom };
    const change: Change = entry.deleted
      ? { type: 'remove', ...base }
      : { type: 'upsert', ...base, text: text! };
    await db.apply([change]);
  }
  for (const date of [undefined, '2030-01-01', ...recorded.cases.map((c) => c.as_of)]) {
    const missing = await db.missingVectors(100, date);
    if (missing.length)
      await db.setVectors(
        missing.map((chunk) => ({
          ...chunk,
          vector: passages[`${workspace}/${chunk.id}/${chunk.revision}`],
        }))
      );
  }
}

function eligible(workspace: string, date: string) {
  const current = new Map<string, Entry>();
  for (const e of history)
    if (e.workspace === workspace && (e.effective_from ?? '') <= date) current.set(e.id, e);
  return new Set([...current.values()].filter((e) => !e.deleted).map((e) => e.id + e.revision));
}

/**
 * The whole fixture on the device: retrieval, the real reranker and the gate. Embeddings
 * are recorded, because the host supplies the embedder. Counts must match decision 021.
 */
export async function gateProbe(report: (message: string) => void) {
  const before = await residentMB();
  const started = performance.now();
  const reranker = await openReranker({
    onProgress: (part) => report(`Downloading model ${Math.round(part * 100)}%`),
  });
  const ready = performance.now() - started;
  // The files are cached now, so this is the load that every later launch pays.
  await reranker.close();
  const reload = performance.now();
  const model = await openReranker();
  const load = performance.now() - reload;
  const loaded = await residentMB();

  const name = compactReranker.gate.reranker as keyof (typeof recorded.cases)[0]['scores'];
  const counts = { supported: 0, correct: 0, wrong: 0, falseSupport: 0, leaks: 0, abstained: 0 };
  const times: number[] = [];
  let largest = 0;
  let peak = loaded;
  try {
    for (const workspace of ['hotel', 'restaurant']) {
      const db = await openEvidenceKit({
        workspace: '__gate_' + workspace,
        embedding: { model: vectors.model, dimension: vectors.dimension },
        gate: compactReranker.gate,
      });
      try {
        await seed(db, workspace);
        for (const item of recorded.cases.filter((c) => c.workspace === workspace)) {
          const { query, expected } = fixture.queries[item.index] as {
            query: string;
            expected: string | null;
          };
          const allowed = eligible(workspace, item.as_of);
          const found = await db.hybrid({
            query,
            vector: vectors.queries[item.index],
            asOf: item.as_of,
          });
          if (found.status !== 'candidates') throw Error('Expected candidates for ' + query);
          counts.leaks += found.hits.filter((h) => !allowed.has(h.id + h.revision)).length;
          const start = performance.now();
          const scores = await model.score(
            query,
            found.hits.map((h) => h.quote)
          );
          times.push(performance.now() - start);
          peak = Math.max(peak, await residentMB());
          // Compare with the desktop scores where both runs saw the same passage.
          found.hits.forEach((hit, i) => {
            const at = item.candidates.findIndex((c) => c.id === hit.id);
            if (at >= 0) largest = Math.max(largest, Math.abs(scores[i] - item.scores[name][at]));
          });
          const answer = await db.verify(found.queryId, scores);
          if (answer.status !== 'supported') counts.abstained++;
          else {
            counts.supported++;
            if (!expected) counts.falseSupport++;
            else if (answer.hits[0].id === expected) counts.correct++;
            else counts.wrong++;
          }
          report(`Checked ${times.length} of ${recorded.cases.length} questions`);
        }
      } finally {
        await db.close();
      }
    }
  } finally {
    await model.close();
  }
  const recordedCorrect = recorded.cases.filter(
    (c) => c.expected_answer && (c.expected[name] as { id?: string }).id === c.expected_answer
  ).length;
  const round = (value: number) => Math.round(value * 10) / 10;
  const result = {
    probe: 'gate',
    ...counts,
    recordedCorrect,
    largestScoreDifference: Number(largest.toFixed(4)),
    scoreMedianMs: round(median(times)),
    scoreMaxMs: round(Math.max(...times)),
    firstOpenMs: round(ready),
    cachedLoadMs: round(load),
    residentMB: { before: round(before), loaded: round(loaded), peak: round(peak) },
    closedMB: round(await residentMB()),
  };
  const json = JSON.stringify(result);
  console.info('Evidence gate', json);
  const log = await openDatabaseAsync('bench-report.db', { useNewConnection: true });
  try {
    await log.execAsync('CREATE TABLE IF NOT EXISTS report (at TEXT NOT NULL, json TEXT NOT NULL)');
    await log.runAsync('INSERT INTO report VALUES (?, ?)', [new Date().toISOString(), json]);
  } finally {
    await log.closeAsync();
  }
  const ok = !counts.falseSupport && !counts.leaks && counts.correct + 2 >= recordedCorrect;
  return (ok ? 'Gate passed ' : 'Gate failed ') + JSON.stringify(result, null, 1);
}
