import type { NativeProbe } from './ExpoEvidenceKit.types';
import native from './ExpoEvidenceKitModule';

export type { NativeProbe };

/** Diagnostic round trip through the installed native module. */
export async function probeAsync(text: string): Promise<NativeProbe> {
  return native.probeAsync(text);
}
