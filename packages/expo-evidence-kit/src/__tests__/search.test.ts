import { openEvidenceKit } from '../search';

const mockRequest = jest.fn();
jest.mock('expo', () => ({
  requireNativeModule: () =>
    new Proxy(
      {},
      {
        get:
          (_, name) =>
          (...args: unknown[]) =>
            mockRequest(name, ...args),
      }
    ),
}));

beforeEach(() => {
  mockRequest.mockReset().mockResolvedValue({ value: 1 });
});

const config = (changes = {}) => ({
  ukrainian: false,
  prefix: 'INV-',
  alphanumeric: false,
  ...changes,
});

test('scopes writes and exact metadata queries to the native handle', async () => {
  const index = await openEvidenceKit({ workspace: 'hotel' });
  await index.upsert({ id: 'doc', revision: 2, text: 'Київ' });
  expect(mockRequest).toHaveBeenLastCalledWith(
    'applyChanges',
    1,
    [{ id: 'doc', revision: 2, section: { anchor: 'body', code: '', text: 'Київ' } }],
    false
  );
  await index.search({ query: '', code: 'INV-418' });
  expect(mockRequest).toHaveBeenLastCalledWith('queryIndex', 1, {
    query: '',
    code: 'INV-418',
    limit: 5,
    exact: false,
  });
  await expect(
    index.remove({ id: 'doc', revision: Number.MAX_SAFE_INTEGER + 1 })
  ).rejects.toMatchObject({ code: 'INVALID_REVISION' });
  mockRequest.mockResolvedValueOnce({ error: 'STALE' });
  await expect(index.remove({ id: 'doc', revision: 1 })).rejects.toMatchObject({ code: 'STALE' });
  await index.close();
  await index.close();
  await expect(index.search({ query: 'test' })).rejects.toMatchObject({ code: 'CLOSED' });
  expect(mockRequest).toHaveBeenCalledTimes(5);
});

test('account changes discard late native results and stale cleanup', async () => {
  const index = await openEvidenceKit({ workspace: 'hotel' });
  let finish!: (value: unknown) => void;
  mockRequest.mockImplementationOnce(
    () =>
      new Promise<unknown>((resolve) => {
        finish = resolve;
      })
  );
  const pending = index.search({ query: 'pay' });
  await Promise.resolve();
  const next = openEvidenceKit({ workspace: 'restaurant' });
  finish({ value: { hits: [] } });
  await expect(pending).rejects.toMatchObject({ code: 'CLOSED' });
  const other = await next;
  await index.close();
  expect(mockRequest).toHaveBeenLastCalledWith('openIndex', 'restaurant', config());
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
  expect(mockRequest).toHaveBeenLastCalledWith('openIndex', 'hotel', config({ ukrainian: true }));
  mockRequest.mockResolvedValueOnce({ error: 'CONFLICT' });
  await expect(index.upsert({ id: 'a', revision: 1, text: 'три дні' })).rejects.toMatchObject({
    code: 'CONFLICT',
  });
  await index.close();
  expect(mockRequest).toHaveBeenCalledTimes(3);
});

test('code lookup uses the scoped native path and respects cancellation', async () => {
  const index = await openEvidenceKit({ workspace: 'hotel' });
  const result = { status: 'insufficient_evidence', hits: [] };
  mockRequest.mockResolvedValueOnce({ value: result });
  const query = 'Коли оплатити INV-418?';
  await expect(index.lookupCode({ query })).resolves.toEqual(result);
  expect(mockRequest).toHaveBeenLastCalledWith('queryIndex', 1, { query, limit: 1, exact: true });
  const controller = new AbortController();
  controller.abort();
  await expect(index.lookupCode({ query, signal: controller.signal })).rejects.toMatchObject({
    code: 'CANCELLED',
  });
  await expect(index.lookupCode({ query: 'a'.repeat(1025) })).rejects.toMatchObject({
    code: 'INVALID_QUERY',
  });
  await index.close();
  expect(mockRequest).toHaveBeenCalledTimes(3);
});

test('migration count is scoped to the current workspace handle', async () => {
  const index = await openEvidenceKit({ workspace: 'hotel' });
  mockRequest.mockResolvedValueOnce({ value: 2 });
  await expect(index.migrationSkippedCodes()).resolves.toBe(2);
  expect(mockRequest).toHaveBeenLastCalledWith('migrationSkippedCodes', 1);
  await index.close();
  await expect(index.migrationSkippedCodes()).rejects.toMatchObject({ code: 'CLOSED' });
});

test('opens, looks up and changes patterns on the current native handle', async () => {
  const codePattern = { prefix: 'PO-', body: 'alphanumeric' } as const;
  const index = await openEvidenceKit({ workspace: 'orders', codePattern });
  expect(mockRequest).toHaveBeenLastCalledWith(
    'openIndex',
    'orders',
    config({ prefix: 'PO-', alphanumeric: true })
  );
  await index.lookupCode({ query: 'Where is PO-A7?' });
  expect(mockRequest).toHaveBeenLastCalledWith('queryIndex', 1, {
    query: 'Where is PO-A7?',
    limit: 1,
    exact: true,
  });
  const digits = { prefix: 'PO-', body: 'digits' } as const;
  mockRequest.mockResolvedValueOnce({ value: 3 });
  await expect(index.changeCodePattern(digits)).resolves.toBe(3);
  expect(mockRequest).toHaveBeenLastCalledWith('changeCodePattern', 1, 'PO-', false);
  await index.close();
  await expect(index.changeCodePattern(digits)).rejects.toMatchObject({ code: 'CLOSED' });
});

test('rejects empty prefixes before dispatch and preserves configuration errors', async () => {
  const codePattern = { prefix: '', body: 'digits' } as const;
  await expect(openEvidenceKit({ workspace: 'a', codePattern })).rejects.toThrow(/Code prefix/);
  expect(mockRequest).not.toHaveBeenCalled();
  const db = await openEvidenceKit({ workspace: 'a' });
  await expect(db.changeCodePattern(codePattern)).rejects.toMatchObject({
    code: 'INVALID_CODE_PREFIX',
  });
  mockRequest.mockResolvedValueOnce({ error: 'CONFIG_MISMATCH' });
  await expect(openEvidenceKit({ workspace: 'a', ukrainian: true })).rejects.toMatchObject({
    code: 'CONFIG_MISMATCH',
  });
});

test('sends one atomic batch and reports indexed failures', async () => {
  const db = await openEvidenceKit({ workspace: 'a' });
  const changes = Array.from({ length: 100 }, (_, i) => ({
    type: 'remove' as const,
    id: String(i),
    revision: 1,
  }));
  await db.apply(changes);
  expect(mockRequest).toHaveBeenCalledTimes(2);
  expect(mockRequest.mock.calls[1][2]).toHaveLength(100);
  await expect(db.apply([...changes, changes[0]])).rejects.toMatchObject({
    code: 'INVALID_REQUEST',
  });
  await expect(db.apply([changes[0], { ...changes[1], revision: -1 }])).rejects.toMatchObject({
    code: 'INVALID_REVISION',
    index: 1,
  });
  expect(mockRequest).toHaveBeenCalledTimes(2);
  mockRequest.mockResolvedValueOnce({ error: 'CONFLICT', index: 99 });
  await expect(db.apply(changes)).rejects.toMatchObject({ code: 'CONFLICT', index: 99 });
  await db.close();
});

test('passes dates and keeps candidates separate until verification', async () => {
  const db = await openEvidenceKit({ workspace: 'a' });
  const asOf = '2025-03-01';
  await db.upsert({ id: 'doc', revision: 2, text: 'Due', effectiveFrom: asOf });
  expect(mockRequest).toHaveBeenLastCalledWith(
    'applyChanges',
    1,
    [expect.objectContaining({ effectiveFrom: asOf })],
    false
  );
  const candidates = { status: 'candidates', queryId: 7, hits: [] };
  mockRequest.mockResolvedValueOnce({ value: candidates });
  await expect(db.search({ query: 'Due', asOf })).resolves.toEqual(candidates);
  expect(mockRequest).toHaveBeenLastCalledWith('queryIndex', 1, expect.objectContaining({ asOf }));
  await db.verify(7, [0.5]);
  expect(mockRequest).toHaveBeenLastCalledWith('verify', 1, 7, [0.5]);
  await db.close();
});

test('dated reads and refusal counts pass through unchanged', async () => {
  const index = await openEvidenceKit({ workspace: 'dated' });
  mockRequest.mockResolvedValueOnce({ value: null });
  await index.read('terms', '2027-01-01');
  expect(mockRequest).toHaveBeenLastCalledWith('readRow', expect.anything(), 'terms', '2027-01-01');
  await expect(index.read('terms', 'soon')).rejects.toMatchObject({ code: 'INVALID_QUERY' });
  const refused = { status: 'insufficient_evidence', hits: [], excludedDeleted: 1 };
  mockRequest.mockResolvedValueOnce({ value: refused });
  await expect(index.lookupCode({ query: 'INV-1' })).resolves.toEqual(refused);
  await index.close();
});

test('writes can cancel a schedule, and history can be erased', async () => {
  const index = await openEvidenceKit({ workspace: 'erase' });
  await index.remove({ id: 'terms', revision: 3 }, { supersedeScheduled: true });
  expect(mockRequest).toHaveBeenLastCalledWith('applyChanges', 1, expect.anything(), true);
  mockRequest.mockResolvedValueOnce({ error: 'SCHEDULED_CONFLICT', index: 0 });
  await expect(index.upsert({ id: 'terms', revision: 3, text: 'x' })).rejects.toMatchObject({
    code: 'SCHEDULED_CONFLICT',
    index: 0,
  });
  mockRequest.mockResolvedValueOnce({ value: 2 });
  await expect(index.compact('2027-01-01')).resolves.toBe(2);
  expect(mockRequest).toHaveBeenLastCalledWith('compact', 1, '2027-01-01');
  await expect(index.compact('soon')).rejects.toMatchObject({ code: 'INVALID_QUERY' });
  mockRequest.mockResolvedValueOnce({ value: true });
  await expect(index.deleteV1Archive()).resolves.toBe(true);
  await index.close();
});

test('backfills dated chunks and snapshots vector inputs', async () => {
  const index = await openEvidenceKit({
    workspace: 'hotel',
    embedding: { model: 'test', dimension: 2 },
  });
  expect(mockRequest).toHaveBeenLastCalledWith(
    'openIndex',
    'hotel',
    config({ model: 'test', dimension: 2 })
  );
  await index.missingVectors(2, '2026-03-01');
  expect(mockRequest).toHaveBeenLastCalledWith('missingVectors', 1, 2, '2026-03-01');
  const vector = [1, 0];
  const chunk = { id: 'a', revision: 2, anchor: 'body', start: 0, end: 3 };
  const pending = index.setVectors([{ ...chunk, vector }]);
  vector[0] = 0;
  await pending;
  expect(mockRequest).toHaveBeenLastCalledWith('setVectors', 1, [{ ...chunk, vector: [1, 0] }]);
  await index.hybrid({ query: 'due', vector: [0, 1], wait: false });
  expect(mockRequest).toHaveBeenLastCalledWith(
    'hybrid',
    1,
    expect.objectContaining({ query: 'due' }),
    [0, 1]
  );
  await expect(index.hybrid({ query: 'due', vector: [0] })).rejects.toMatchObject({
    code: 'INVALID_QUERY',
  });
});

test('rejects bad backfill input before the bridge and names the update', async () => {
  const index = await openEvidenceKit({
    workspace: 'hotel',
    embedding: { model: 'test', dimension: 2 },
  });
  const calls = mockRequest.mock.calls.length;
  const chunk = { id: 'a', revision: 1, anchor: 'body', start: 0, end: 3 };
  await expect(
    index.setVectors([
      { ...chunk, vector: [1, 0] },
      { ...chunk, vector: [1] },
    ])
  ).rejects.toMatchObject({ code: 'INVALID_DOCUMENT', index: 1 });
  await expect(index.missingVectors(1, 'today')).rejects.toMatchObject({ code: 'INVALID_QUERY' });
  await expect(index.hybrid({ query: 'due', asOf: 'today' })).rejects.toMatchObject({
    code: 'INVALID_QUERY',
  });
  expect(mockRequest.mock.calls.length).toBe(calls);
});

test('a waiting vector query releases the queue for keyword and exact requests', async () => {
  const index = await openEvidenceKit({
    workspace: 'loading',
    embedding: { model: 'test', dimension: 2 },
  });
  let loaded = false;
  mockRequest.mockImplementation(async (name) => {
    if (name === 'hybrid' && !loaded) return { error: 'BUSY' };
    return { value: { status: 'insufficient_evidence', hits: [] } };
  });
  const options = { query: 'payment', vector: [1, 0] };
  await expect(index.hybrid({ ...options, wait: false })).rejects.toMatchObject({ code: 'BUSY' });
  const pendingSearch = index.hybrid(options);
  try {
    await index.search({ query: 'payment' });
    await index.lookupCode({ query: 'INV-1' });
    expect(mockRequest.mock.calls.slice(-3).map(([name]) => name)).toEqual([
      'hybrid',
      'queryIndex',
      'queryIndex',
    ]);
  } finally {
    loaded = true;
  }
  await expect(pendingSearch).resolves.toMatchObject({ status: 'insufficient_evidence' });
});

test('passes the gate to the workspace and rejects an unusable one', async () => {
  const gate = { reranker: 'fixture', kind: 'margin', threshold: 0.25 } as const;
  const index = await openEvidenceKit({ workspace: 'gated', gate });
  expect(mockRequest).toHaveBeenLastCalledWith(
    'openIndex',
    'gated',
    config({ reranker: 'fixture', margin: true, threshold: 0.25 })
  );
  await index.close();
  for (const bad of [{ reranker: ' ' }, { kind: 'best' }, { threshold: NaN }])
    await expect(
      openEvidenceKit({ workspace: 'gated', gate: { ...gate, ...bad } as typeof gate })
    ).rejects.toMatchObject({ code: 'INVALID_REQUEST' });
});

test('embedding fields cannot override workspace options', async () => {
  const embedding = { model: 'm', dimension: 2, prefix: 'X', ukrainian: true, reranker: 'bad' };
  await openEvidenceKit({ workspace: 'hotel', embedding });
  expect(mockRequest).toHaveBeenLastCalledWith('openIndex', 'hotel', {
    prefix: 'INV-',
    alphanumeric: false,
    ukrainian: false,
    model: 'm',
    dimension: 2,
  });
});

test('explicit configuration changes update live vector validation', async () => {
  const db = await openEvidenceKit({
    workspace: 'hotel',
    embedding: { model: 'old', dimension: 2 },
  });
  await db.changeGate({ kind: 'margin', threshold: 0.1, reranker: 'new' });
  expect(mockRequest).toHaveBeenLastCalledWith('changeGate', 1, 'new', true, 0.1);
  await db.changeEmbeddingModel({ model: 'new', dimension: 3 });
  expect(mockRequest).toHaveBeenLastCalledWith('changeEmbeddingModel', 1, 'new', 3);
  await db.hybrid({ query: 'due', vector: [1, 0, 0] });
  await expect(db.hybrid({ query: 'due', vector: [1, 0] })).rejects.toMatchObject({
    code: 'INVALID_QUERY',
  });
});
