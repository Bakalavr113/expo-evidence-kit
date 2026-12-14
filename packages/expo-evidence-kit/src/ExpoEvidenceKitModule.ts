import { requireNativeModule } from 'expo';

import type { NativeProbe } from './ExpoEvidenceKit.types';

export default requireNativeModule<{
  probeAsync(text: string): Promise<NativeProbe>;
}>('ExpoEvidenceKit');
