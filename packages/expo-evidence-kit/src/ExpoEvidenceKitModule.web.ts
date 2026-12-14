export default {
  async cosineSimilarity(): Promise<never> {
    throw new Error('ExpoEvidenceKit requires iOS or Android.');
  },
  async probeAsync(_text: string): Promise<never> {
    throw new Error('ExpoEvidenceKit requires an iOS or Android development build.');
  },
};
