export type NativeProbe = {
  platform: 'ios' | 'android';
  text: string;
};

export type SearchSample = { milliseconds: number; ids: string[]; scores: number[] };
export type BenchmarkResult = { memory: number; samples: SearchSample[] };
