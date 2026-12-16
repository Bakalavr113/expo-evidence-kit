import { change, librarySearch, openLibrary } from '../../example/library';

const mockIndex = {
  read: jest.fn(),
  upsert: jest.fn(),
  remove: jest.fn(),
  lookupCode: jest.fn(),
  search: jest.fn(),
  close: jest.fn(),
};

jest.mock('expo-evidence-kit', () => ({ openEvidenceKit: async () => mockIndex }), {
  virtual: true,
});

test('the library seeds only absent rows and sends just the query for ranking', async () => {
  const deleted = { id: 'INV-418', revision: 3, section: null };
  mockIndex.read.mockImplementation(async (id) => (id === deleted.id ? deleted : null));
  const db = await openLibrary('Hotel');
  expect(mockIndex.upsert).toHaveBeenCalledTimes(3);
  expect(mockIndex.upsert).not.toHaveBeenCalledWith(expect.objectContaining({ id: deleted.id }));
  mockIndex.read.mockClear();
  const { signal } = new AbortController();
  mockIndex.search.mockResolvedValue({ status: 'candidates', hits: [] });
  mockIndex.lookupCode.mockResolvedValue({ hits: [] });
  const result = await librarySearch(db, 'Hotel', 'payment', signal);
  expect(result.status).toBe('candidates');
  expect(result.removed).toEqual([{ id: deleted.id, revision: 3 }]);
  expect(mockIndex.search).toHaveBeenCalledWith({ query: 'payment', signal });
  await librarySearch(db, 'Hotel', 'INV-418', signal);
  expect(mockIndex.lookupCode).toHaveBeenCalledWith({ query: 'INV-418', signal });
  expect(mockIndex.read).not.toHaveBeenCalled();
  await librarySearch(db, 'Hotel', 'pay Inv-418?', signal);
  expect(mockIndex.lookupCode).toHaveBeenLastCalledWith({ query: 'pay INV-418?', signal });
  await librarySearch(db, 'Hotel', 'po-127', signal);
  expect(mockIndex.read).toHaveBeenLastCalledWith('PO-127');
  await librarySearch(db, 'Hotel', 'opS-09', signal);
  expect(mockIndex.read).toHaveBeenLastCalledWith('OPS-09');
  await change(db, 'Hotel', deleted, undefined);
  expect(mockIndex.upsert).toHaveBeenLastCalledWith(
    expect.objectContaining({ id: deleted.id, revision: 4 })
  );
  expect(db.removed.size).toBe(0);
});

test('Purchasing seeds PO metadata and routes prose through native lookup', async () => {
  jest.clearAllMocks();
  mockIndex.read.mockResolvedValue(null);
  mockIndex.lookupCode.mockResolvedValue({ hits: [] });
  const db = await openLibrary('Purchasing');
  expect(db.pattern).toEqual({ prefix: 'PO-', body: 'alphanumeric' });
  expect(mockIndex.upsert).toHaveBeenCalledWith(
    expect.objectContaining({ id: 'PO-A7', code: 'PO-A7' })
  );
  mockIndex.read.mockClear();
  const { signal } = new AbortController();
  await librarySearch(db, 'Purchasing', 'Find po-A7', signal);
  expect(mockIndex.lookupCode).toHaveBeenCalledWith({ query: 'Find PO-A7', signal });
  expect(mockIndex.read).not.toHaveBeenCalled();
  expect(mockIndex.search).not.toHaveBeenCalled();
  await db.close();
});
