import type { NativeProbe } from './ExpoEvidenceKit.types';
import native from './ExpoEvidenceKitModule';

export type { NativeProbe };

/** Diagnostic round trip through the installed native module. */
export async function probeAsync(text: string): Promise<NativeProbe> {
  return native.probeAsync(text);
}

/** Sends small vectors to Rust as f32 values. Keep corpus-sized data native. */
export async function cosineSimilarity(
  left: readonly number[],
  right: readonly number[]
): Promise<number> {
  return native.cosineSimilarity(left, right);
}

export type { BenchmarkResult, SearchSample } from './ExpoEvidenceKit.types';

/** Playground diagnostics. One synthetic batch has 1,000 rows and five timed queries. */
export async function benchmarkBatch(index: number) {
  if (!Number.isInteger(index) || index < 0 || index >= 250) throw new RangeError('Invalid batch');
  return native.benchmarkBatch(index);
}

export async function residentMB(): Promise<number> {
  return native.residentMB();
}
export * from './search';
export * from './reranker';
