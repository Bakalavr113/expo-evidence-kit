import { openEvidenceKit, rankEvidence } from '../search';

const mockRequest = jest.fn();
jest.mock('expo', () => ({
  requireNativeModule: () => ({ searchRequest: (body: string) => mockRequest(JSON.parse(body)) }),
}));

beforeEach(() => {
  mockRequest.mockReset().mockResolvedValue('{"value":1}');
});

test('scopes writes and exact metadata queries to the native handle', async () => {
  const index = await openEvidenceKit({ workspace: 'hotel' });
  await index.upsert({ id: 'doc', revision: 2, text: 'Київ' });
  expect(mockRequest).toHaveBeenLastCalledWith({
    op: 'upsert',
    handle: 1,
    id: 'doc',
    revision: 2,
    section: { anchor: 'body', code: '', text: 'Київ' },
  });
  await index.search({ query: '', code: 'INV-418' });
  expect(mockRequest).toHaveBeenLastCalledWith({
    op: 'search',
    handle: 1,
    query: '',
    code: 'INV-418',
    limit: 5,
  });
  await expect(
    index.remove({ id: 'doc', revision: Number.MAX_SAFE_INTEGER + 1 })
  ).rejects.toMatchObject({ code: 'INVALID_REVISION' });
  mockRequest.mockResolvedValueOnce('{"error":"STALE"}');
  await expect(index.remove({ id: 'doc', revision: 1 })).rejects.toMatchObject({ code: 'STALE' });
  await index.close();
  await index.close();
  await expect(index.search({ query: 'test' })).rejects.toMatchObject({ code: 'CLOSED' });
  expect(mockRequest).toHaveBeenCalledTimes(5);
});

test('account changes discard late native results and stale cleanup', async () => {
  const index = await openEvidenceKit({ workspace: 'hotel' });
  let finish!: (value: string) => void;
  mockRequest.mockImplementationOnce(
    () =>
      new Promise<string>((resolve) => {
        finish = resolve;
      })
  );
  const pending = index.search({ query: 'pay' });
  await Promise.resolve();
  const next = openEvidenceKit({ workspace: 'restaurant' });
  finish('{"value":{"hits":[]}}');
  await expect(pending).rejects.toMatchObject({ code: 'CLOSED' });
  const other = await next;
  await index.close();
  expect(mockRequest).toHaveBeenLastCalledWith({ op: 'open', workspace: 'restaurant' });
  await other.close();
});

test('aborted searches never reach native when queued', async () => {
  const index = await openEvidenceKit({ workspace: 'hotel' });
  const controller = new AbortController();
  const result = index.search({ query: 'a', signal: controller.signal });
  controller.abort();
  await expect(result).rejects.toMatchObject({ code: 'CANCELLED' });
  expect(mockRequest).toHaveBeenCalledTimes(1);
  await index.close();
});

test('rejects oversized payloads and limits outstanding writes before native dispatch', async () => {
  const index = await openEvidenceKit({ workspace: 'small' });
  await expect(
    index.upsert({ id: 'a', revision: 1, text: 'a'.repeat(16385) })
  ).rejects.toMatchObject({ code: 'INVALID_DOCUMENT' });
  const writes = Array.from({ length: 32 }, (_, revision) =>
    index.upsert({ id: 'doc', revision, text: 'hello' })
  );
  await expect(index.upsert({ id: 'doc', revision: 33, text: 'next' })).rejects.toMatchObject({
    code: 'BUSY',
  });
  await Promise.all(writes);
  await index.close();
});

test('opts into Ukrainian analysis and reports native write conflicts without retrying', async () => {
  const index = await openEvidenceKit({ workspace: 'hotel', ukrainian: true });
  expect(mockRequest).toHaveBeenLastCalledWith({ op: 'open', workspace: 'hotel', ukrainian: true });
  mockRequest.mockResolvedValueOnce('{"error":"CONFLICT"}');
  await expect(index.upsert({ id: 'a', revision: 1, text: 'три дні' })).rejects.toMatchObject({
    code: 'CONFLICT',
  });
  await index.close();
  expect(mockRequest).toHaveBeenCalledTimes(3);
});

test('invoice lookup uses the scoped native path and respects cancellation', async () => {
  const index = await openEvidenceKit({ workspace: 'hotel' });
  const result = { status: 'insufficient_evidence', hits: [] };
  mockRequest.mockResolvedValueOnce(JSON.stringify({ value: result }));
  const query = 'Коли оплатити INV-418?';
  await expect(index.lookupInvoice({ query })).resolves.toEqual(result);
  expect(mockRequest).toHaveBeenLastCalledWith({ op: 'invoice', handle: 1, query });
  const controller = new AbortController();
  controller.abort();
  await expect(index.lookupInvoice({ query, signal: controller.signal })).rejects.toMatchObject({
    code: 'CANCELLED',
  });
  await expect(index.lookupInvoice({ query: 'a'.repeat(1025) })).rejects.toMatchObject({
    code: 'INVALID_QUERY',
  });
  await index.close();
  expect(mockRequest).toHaveBeenCalledTimes(3);
});

test('rank bounds and cancellation protect the native snapshot', async () => {
  const score = { workspace: 'hotel', id: 'a', revision: 2, score: 1 };
  const input = {
    workspace: 'hotel',
    keyword: [score],
    active: [{ id: 'a', revision: 2, section: { code: '', anchor: 'p', text: 'Київ' } }],
  };
  await expect(
    rankEvidence({ ...input, keyword: [{ ...score, score: NaN }] })
  ).rejects.toMatchObject({ code: 'INVALID_REQUEST' });
  const controller = new AbortController();
  const pending = rankEvidence({ ...input, signal: controller.signal });
  controller.abort();
  await expect(pending).rejects.toMatchObject({ code: 'CANCELLED' });
  expect(mockRequest).not.toHaveBeenCalled();
  mockRequest.mockResolvedValueOnce('{"value":{"status":"insufficient_evidence","hits":[]}}');
  await rankEvidence(input);
  expect(mockRequest).toHaveBeenCalledWith({ ...input, op: 'rank', limit: 5 });
});

test('migration count is scoped to the current workspace handle', async () => {
  const index = await openEvidenceKit({ workspace: 'hotel' });
  mockRequest.mockResolvedValueOnce('{"value":2}');
  await expect(index.migrationSkippedCodes()).resolves.toBe(2);
  expect(mockRequest).toHaveBeenLastCalledWith({ op: 'migration', handle: 1 });
  await index.close();
  await expect(index.migrationSkippedCodes()).rejects.toMatchObject({ code: 'CLOSED' });
});

test('opens, looks up and changes patterns on the current native handle', async () => {
  const codePattern = { prefix: 'PO-', body: 'alphanumeric' } as const;
  const index = await openEvidenceKit({ workspace: 'orders', codePattern });
  expect(mockRequest).toHaveBeenLastCalledWith({ op: 'open', workspace: 'orders', codePattern });
  await index.lookupCode({ query: 'Where is PO-A7?' });
  expect(mockRequest).toHaveBeenLastCalledWith({
    op: 'lookupCode',
    query: 'Where is PO-A7?',
    handle: 1,
  });
  const digits = { prefix: 'PO-', body: 'digits' } as const;
  mockRequest.mockResolvedValueOnce('{"value":3}');
  await expect(index.changeCodePattern(digits)).resolves.toBe(3);
  expect(mockRequest).toHaveBeenLastCalledWith({
    op: 'changeCodePattern',
    handle: 1,
    codePattern: digits,
  });
  await index.close();
  await expect(index.changeCodePattern(digits)).rejects.toMatchObject({ code: 'CLOSED' });
});
