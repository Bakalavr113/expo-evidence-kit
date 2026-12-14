export default {
  async benchmarkBatch(): Promise<never> {
    throw new Error('Native benchmark unavailable');
  },
  async residentMB(): Promise<never> {
    throw new Error('Native memory sampling unavailable');
  },
  async cosineSimilarity(): Promise<never> {
    throw new Error('ExpoEvidenceKit requires iOS or Android.');
  },
  async probeAsync(_text: string): Promise<never> {
    throw new Error('ExpoEvidenceKit requires an iOS or Android development build.');
  },
};
