export default {
  async probeAsync(_text: string): Promise<never> {
    throw new Error('ExpoEvidenceKit requires an iOS or Android development build.');
  },
};
