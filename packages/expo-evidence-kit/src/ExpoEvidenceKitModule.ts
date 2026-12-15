import { requireNativeModule } from 'expo';

import type { BenchmarkResult, NativeProbe } from './ExpoEvidenceKit.types';

export default requireNativeModule<{
  searchRequest(request: string): Promise<string>;
  benchmarkBatch(index: number): Promise<BenchmarkResult>;
  residentMB(): Promise<number>;
  cosineSimilarity(left: readonly number[], right: readonly number[]): Promise<number>;
  probeAsync(text: string): Promise<NativeProbe>;
}>('ExpoEvidenceKit');
