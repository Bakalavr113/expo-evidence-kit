import * as api from '../index';

jest.mock('expo', () => ({ requireNativeModule: () => ({}) }));

test('playground diagnostics stay out of the retrieval entry point', () => {
  for (const name of ['benchmarkBatch', 'probeAsync', 'cosineSimilarity', 'residentMB']) {
    expect(api).not.toHaveProperty(name);
  }
});
