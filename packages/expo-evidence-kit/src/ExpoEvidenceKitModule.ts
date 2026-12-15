import { requireNativeModule } from 'expo';

import type { BenchmarkResult, NativeProbe } from './ExpoEvidenceKit.types';
import type { StoredRow, SearchResult, RankedCitation, CandidateScore } from './search';

export type Reply<T> = Promise<{ value: T } | { error: string; index?: number }>;
export type NativeChange = StoredRow & { effectiveFrom?: string };
export type NativeQuery = {
  query: string;
  limit: number;
  exact: boolean;
  code?: string;
  asOf?: string;
};

export default requireNativeModule<{
  openIndex(name: string, ukrainian: boolean, prefix: string, alphanumeric: boolean): Reply<number>;
  closeIndex(handle: number): Reply<void>;
  migrationSkippedCodes(handle: number): Reply<number>;
  changeCodePattern(handle: number, prefix: string, alphanumeric: boolean): Reply<number>;
  readRow(handle: number, id: string, asOf: string | null): Reply<StoredRow | null>;
  applyChanges(handle: number, changes: NativeChange[]): Reply<void>;
  queryIndex(handle: number, query: NativeQuery): Reply<SearchResult>;
  verify(handle: number, id: number, scores: number[]): Reply<SearchResult>;
  rankSnapshot(
    workspace: string,
    rows: StoredRow[],
    keyword: CandidateScore[],
    semantic: CandidateScore[] | null,
    limit: number
  ): Reply<{ status: SearchResult['status']; hits: RankedCitation[] }>;

  benchmarkBatch(index: number): Promise<BenchmarkResult>;
  residentMB(): Promise<number>;
  cosineSimilarity(left: readonly number[], right: readonly number[]): Promise<number>;
  probeAsync(text: string): Promise<NativeProbe>;
}>('ExpoEvidenceKit');
