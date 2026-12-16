import { compactReranker, openReranker } from '../reranker';

const mockNative = {
  rerankerAvailable: jest.fn(),
  downloadFile: jest.fn(),
  pruneRerankerCache: jest.fn(),
  openReranker: jest.fn(),
  scorePairs: jest.fn(),
  closeReranker: jest.fn(),
  addListener: jest.fn(),
};
// Imports run before the mock object exists, so look each function up when it is called.
jest.mock('expo', () => ({
  requireNativeModule: () =>
    new Proxy(
      {},
      {
        get:
          (_, name: keyof typeof mockNative) =>
          (...args: unknown[]) =>
            mockNative[name](...args),
      }
    ),
}));

beforeEach(() => {
  jest.resetAllMocks();
  mockNative.rerankerAvailable.mockResolvedValue(true);
  mockNative.pruneRerankerCache.mockResolvedValue({ value: null });
  mockNative.addListener.mockReturnValue({ remove: jest.fn() });
  mockNative.downloadFile.mockImplementation(async (url) => ({ value: 'cache/' + url.slice(-4) }));
  mockNative.openReranker.mockResolvedValue({ value: 3 });
  mockNative.scorePairs.mockResolvedValue({ value: [0.9] });
  mockNative.closeReranker.mockResolvedValue({ value: null });
});

test('downloads pinned files with checksums and reports progress', async () => {
  const progress: number[] = [];
  const reranker = await openReranker({ onProgress: (value) => progress.push(value) });
  const { model, tokenizer } = compactReranker;
  expect(mockNative.downloadFile.mock.calls).toEqual(
    [tokenizer, model].map(({ url, sha256, bytes }) => [url, sha256, bytes])
  );
  expect(mockNative.openReranker).toHaveBeenCalledWith('cache/onnx', 'cache/json');
  expect(progress.at(-1)).toBe(1);
  await expect(reranker.score('due?', ['Due in 14 days'])).resolves.toEqual([0.9]);
  expect(mockNative.scorePairs).toHaveBeenCalledWith(3, 'due?', ['Due in 14 days']);
  for (const [question, passages] of [
    [' ', ['a']],
    ['a', []],
    ['a', Array(26).fill('a')],
  ] as const)
    await expect(reranker.score(question, passages)).rejects.toMatchObject({
      code: 'INVALID_QUERY',
    });
  await reranker.close();
  expect(mockNative.closeReranker).toHaveBeenCalledWith(3);
});

test('refuses without the build option, over plain HTTP and on a bad download', async () => {
  const source = { ...compactReranker, model: { ...compactReranker.model, url: 'http://x' } };
  await expect(openReranker({ source })).rejects.toMatchObject({ code: 'INVALID_REQUEST' });
  expect(mockNative.downloadFile).not.toHaveBeenCalled();
  mockNative.downloadFile.mockResolvedValue({ error: 'CHECKSUM_MISMATCH' });
  await expect(openReranker()).rejects.toMatchObject({ code: 'CHECKSUM_MISMATCH' });
  expect(mockNative.openReranker).not.toHaveBeenCalled();
  mockNative.rerankerAvailable.mockResolvedValue(false);
  await expect(openReranker()).rejects.toMatchObject({ code: 'RERANKER_UNAVAILABLE' });
});

test('concurrent opens share downloads and independently close their handles', async () => {
  const [a, b] = await Promise.all([openReranker(), openReranker()]);
  expect(mockNative.downloadFile).toHaveBeenCalledTimes(2);
  expect(mockNative.openReranker).toHaveBeenCalledTimes(1);
  await a.close();
  expect(mockNative.closeReranker).not.toHaveBeenCalled();
  await b.score('a', ['b']);
  await b.close();
  expect(mockNative.closeReranker).toHaveBeenCalledTimes(1);
});

test('prunes retired cache files and keeps verified files after a failed open', async () => {
  mockNative.pruneRerankerCache.mockImplementation(async (keep: string[]) => {
    if (!keep.length) throw Error('cleanup failed');
    return { value: null };
  });
  mockNative.openReranker.mockResolvedValueOnce({ error: 'INFERENCE_FAILED' });
  await expect(openReranker()).rejects.toMatchObject({ code: 'INFERENCE_FAILED' });
  expect(mockNative.pruneRerankerCache.mock.calls).toEqual([
    [[compactReranker.tokenizer.sha256, compactReranker.model.sha256]],
  ]);
  const retry = await openReranker();
  await retry.close();
});

test('web reports native-only operations explicitly', async () => {
  const web = require('../ExpoEvidenceKitModule.web').default;
  await expect(web.rerankerAvailable()).resolves.toBe(false);
  await expect(web.openIndex('hotel', {})).rejects.toThrow(/iOS or Android/);
  await expect(web.scorePairs(1, 'question', ['source'])).rejects.toThrow(/iOS or Android/);
});
