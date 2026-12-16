async function unavailable(): Promise<never> {
  throw new Error('ExpoEvidenceKit requires an iOS or Android development build.');
}
export default {
  async rerankerAvailable() {
    return false;
  },
  missingVectors: unavailable,
  setVectors: unavailable,
  hybrid: unavailable,
  openIndex: unavailable,
  closeIndex: unavailable,
  migrationSkippedCodes: unavailable,
  changeGate: unavailable,
  changeEmbeddingModel: unavailable,
  changeCodePattern: unavailable,
  readRow: unavailable,
  applyChanges: unavailable,
  compact: unavailable,
  deleteV1Archive: unavailable,
  queryIndex: unavailable,
  verify: unavailable,
  pruneRerankerCache: unavailable,
  downloadFile: unavailable,
  openReranker: unavailable,
  scorePairs: unavailable,
  closeReranker: unavailable,
  benchmarkBatch: unavailable,
  residentMB: unavailable,
  cosineSimilarity: unavailable,
  probeAsync: unavailable,
};
