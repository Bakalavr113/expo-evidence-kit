import { cosineSimilarity, probeAsync } from '../diagnostics';

const mockScore = jest.fn();
const mockProbe = jest.fn();
jest.mock('expo', () => ({
  requireNativeModule: (name: string) => {
    if (name !== 'ExpoEvidenceKit') throw Error(name);
    return {
      cosineSimilarity: (a: number[], b: number[]) => mockScore(a, b),
      probeAsync: (text: string) => mockProbe(text),
    };
  },
}));

test('passes the original multilingual text and native result through', async () => {
  const text = 'INV-418 · Київ · שלום · 🧾';
  const result = { platform: 'android', text };
  mockProbe.mockResolvedValueOnce(result);
  await expect(probeAsync(text)).resolves.toEqual(result);
  expect(mockProbe).toHaveBeenCalledWith(text);
});

test('propagates native failures', async () => {
  mockProbe.mockRejectedValueOnce(new Error('native error'));
  await expect(probeAsync('test')).rejects.toThrow('native error');
});

test('forwards both vectors and preserves native error codes', async () => {
  mockScore.mockResolvedValueOnce(0.8);
  await expect(cosineSimilarity([1, 0], [0.8, 0.6])).resolves.toBe(0.8);
  expect(mockScore).toHaveBeenCalledWith([1, 0], [0.8, 0.6]);
  mockScore.mockRejectedValueOnce({ code: 'ERR_DIMENSION_MISMATCH' });
  await expect(cosineSimilarity([1], [1, 2])).rejects.toMatchObject({
    code: 'ERR_DIMENSION_MISMATCH',
  });
});
