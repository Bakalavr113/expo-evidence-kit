import type { BenchmarkResult, SearchSample } from 'expo-evidence-kit/diagnostics';

export const sizes = [1000, 10000, 100000, 250000];
const dimensions = 384;
const batchSize = 1000;
const queries = 5;

function vector(seed: number) {
  const values = new Float32Array(dimensions);
  for (let j = 0; j < dimensions; j++) {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    values[j] = (seed >>> 16) - 32768;
  }
  return values;
}

function dot(a: Float32Array, b: Float32Array) {
  let total = 0;
  for (let j = 0; j < dimensions; j++) total += a[j] * b[j];
  return total;
}

function normalize(v: Float32Array) {
  const length = Math.sqrt(dot(v, v));
  if (!Number.isFinite(length)) throw Error('Invalid vector');
  if (!length) throw Error('Zero vector');
  for (let j = 0; j < dimensions; j++) v[j] /= length;
  return v;
}

type Hit = { id: string; score: number };

function insert(best: Hit[], id: string, score: number) {
  const worst = best[4];
  if (worst && (score < worst.score || (score === worst.score && id >= worst.id))) return;
  let lo = 0,
    hi = best.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    const prev = best[mid];
    if (prev.score > score || (prev.score === score && prev.id < id)) lo = mid + 1;
    else hi = mid;
  }
  if (lo < 5) {
    if (best.length === 5) best.pop();
    best.splice(lo, 0, { id, score });
  }
}

export async function jsBatch(
  index: number,
  readMemory: () => Promise<number>
): Promise<BenchmarkResult> {
  const rows = Array.from({ length: batchSize }, (_, i) => {
    const seed = index * batchSize + i + 1;
    return { id: String(seed).padStart(6, '0'), values: normalize(vector(seed)) };
  });
  const memory = await readMemory();
  const samples: SearchSample[] = [];
  for (let i = 0; i <= queries; i++) {
    const input = vector(1_000_000 + i);
    const start = performance.now();
    const q = normalize(input);
    const best: Hit[] = [];
    for (const row of rows) insert(best, row.id, Math.max(-1, Math.min(1, dot(row.values, q))));
    const milliseconds = performance.now() - start;
    if (i > 0)
      samples.push({ milliseconds, ids: best.map((h) => h.id), scores: best.map((h) => h.score) });
  }
  return { memory, samples };
}

export function median(values: number[]) {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.floor(sorted.length / 2)];
}

export type Metrics = {
  scan: number;
  elapsed: number;
  memory: number;
  maxGap: number;
  late: number;
  hits: Hit[][];
};

// One top-five list per query is sufficient: the global winners must be
// among the five highest-scoring rows of their own batch.
export async function measure(
  count: number,
  batch: (index: number) => Promise<BenchmarkResult>,
  onProgress: (fraction: number) => void,
  signal: AbortSignal
): Promise<Metrics> {
  if (!sizes.includes(count)) throw Error('Unsupported size');
  const times = Array<number>(queries).fill(0);
  const hits = Array.from({ length: queries }, () => [] as Hit[]);
  const start = performance.now();
  let memory = -1,
    maxGap = 0,
    late = 0,
    frame = 0,
    last = start;
  let resume: (() => void) | undefined;
  function wake() {
    resume?.();
    resume = undefined;
  }
  function tick() {
    const now = performance.now(),
      gap = now - last;
    last = now;
    maxGap = Math.max(maxGap, gap);
    if (gap > 1000 / 30) late++;
    wake();
    frame = requestAnimationFrame(tick);
  }
  frame = requestAnimationFrame(tick);
  // Frames can stop entirely when the app goes into the background.
  signal.addEventListener('abort', wake);
  try {
    for (let i = 0; i < count / batchSize; i++) {
      if (signal.aborted) throw Error('Stopped');
      const result = await batch(i);
      if (signal.aborted) throw Error('Stopped');
      memory = Math.max(memory, result.memory);
      if (result.samples.length !== queries) throw Error('Invalid query count');
      result.samples.forEach(({ milliseconds, ids, scores }, q) => {
        if (
          ids.length !== 5 ||
          scores.length !== 5 ||
          new Set(ids).size !== 5 ||
          !Number.isFinite(milliseconds) ||
          milliseconds < 0
        )
          throw Error('Invalid sample');
        times[q] += milliseconds;
        ids.forEach((id, j) => {
          if (
            !Number.isFinite(scores[j]) ||
            Math.abs(scores[j]) > 1 ||
            !/^\d{6}$/.test(id) ||
            +id <= i * batchSize ||
            +id > (i + 1) * batchSize
          )
            throw Error('Invalid result');
          insert(hits[q], id, scores[j]);
        });
      });
      onProgress(((i + 1) * batchSize) / count);
      if (signal.aborted) throw Error('Stopped');
      // A native call can already span a frame. Avoid an unconditional
      // extra frame per batch, but observe the last gap before reporting.
      if (performance.now() - last >= 1000 / 60 || i + 1 === count / batchSize) {
        await new Promise<void>((resolve) => {
          resume = resolve;
        });
        if (signal.aborted) throw Error('Stopped');
      }
    }
  } finally {
    signal.removeEventListener('abort', wake);
    cancelAnimationFrame(frame);
  }
  return { scan: median(times), elapsed: performance.now() - start, memory, maxGap, late, hits };
}

export function verify(left: Metrics, right: Metrics) {
  for (let i = 0; i < queries; i++) {
    for (let j = 0; j < 5; j++) {
      const a = left.hits[i][j],
        b = right.hits[i][j];
      if (a.id !== b.id || !(Math.abs(a.score - b.score) <= 1e-10))
        throw Error('Ranking mismatch at query ' + (i + 1));
    }
  }
}
