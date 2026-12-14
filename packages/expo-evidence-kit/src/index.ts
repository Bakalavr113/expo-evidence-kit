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
