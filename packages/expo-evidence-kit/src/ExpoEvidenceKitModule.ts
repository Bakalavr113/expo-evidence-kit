import { requireNativeModule } from 'expo';

import type { NativeProbe } from './ExpoEvidenceKit.types';

export default requireNativeModule<{
  cosineSimilarity(left: readonly number[], right: readonly number[]): Promise<number>;
  probeAsync(text: string): Promise<NativeProbe>;
}>('ExpoEvidenceKit');
