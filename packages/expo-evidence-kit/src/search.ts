import native, { type Reply } from './ExpoEvidenceKitModule';
import { type CodePattern, defaultCodePattern } from './codePattern';

export type { CodePattern } from './codePattern';
export { defaultCodePattern } from './codePattern';

export type EvidenceDocument = {
  id: string;
  revision: number;
  effectiveFrom?: string;
  text: string;
  code?: string;
  anchor?: string;
};
export type Citation = {
  workspace: string;
  id: string;
  revision: number;
  anchor: string;
  code: string;
  quote: string;
  start: number;
  end: number;
};
export type Change =
  | ({ type: 'upsert' } & EvidenceDocument)
  | ({ type: 'remove' } & Pick<EvidenceDocument, 'id' | 'revision' | 'effectiveFrom'>);
export type SearchResult =
  | { status: 'supported'; hits: Citation[] }
  | {
      status: 'insufficient_evidence';
      hits: Citation[];
      excludedDeleted?: number;
      excludedSuperseded?: number;
    }
  | { status: 'candidates'; queryId: number; hits: Citation[] };
export type SearchOptions = {
  query: string;
  asOf?: string;
  code?: string;
  limit?: number;
  signal?: AbortSignal;
};
export type StoredRow = {
  id: string;
  revision: number;
  section: { code: string; anchor: string; text: string } | null;
};
export interface EvidenceIndex {
  /** Imported v1 sections retained without a nonmatching code. */
  migrationSkippedCodes(): Promise<number>;
  read(id: string, asOf?: string): Promise<StoredRow | null>;
  apply(changes: readonly Change[]): Promise<void>;
  verify(queryId: number, scores: readonly number[]): Promise<SearchResult>;
  upsert(document: EvidenceDocument): Promise<void>;
  remove(document: Pick<EvidenceDocument, 'id' | 'revision' | 'effectiveFrom'>): Promise<void>;
  search(options: SearchOptions): Promise<SearchResult>;
  /** Return one unambiguous active document matching the workspace pattern. */
  lookupCode(options: Pick<SearchOptions, 'query' | 'signal' | 'asOf'>): Promise<SearchResult>;
  /** Remove nonmatching code postings atomically. Returns the removed posting count. */
  changeCodePattern(pattern: CodePattern): Promise<number>;
  /** Compatibility alias for lookupCode. */
  lookupInvoice(options: Pick<SearchOptions, 'query' | 'signal' | 'asOf'>): Promise<SearchResult>;
  close(): Promise<void>;
}

export class EvidenceError extends Error {
  constructor(
    public readonly code: string,
    public readonly index?: number
  ) {
    super(
      code === 'INVALID_CODE_PREFIX'
        ? 'Code prefix must contain one or more ASCII letters, digits, hyphens or underscores'
        : code
    );
  }
}

let generation = 0;
// Only access the native handle inside queued operations.
let currentHandle: number | undefined;
async function releaseCurrent() {
  const handle = currentHandle;
  currentHandle = undefined;
  if (handle !== undefined) await request(native.closeIndex(handle));
}
let queue = Promise.resolve();
let pending = 0;
const maxPending = 32;
function enqueue<T>(job: () => Promise<T>): Promise<T> {
  pending++;
  const result = queue.then(job).finally(() => {
    pending--;
  });
  queue = result.then(
    () => {},
    () => {}
  );
  return result;
}
async function request<T>(result: Reply<T>): Promise<T> {
  const reply = await result;
  if ('error' in reply) throw new EvidenceError(reply.error, reply.index);
  return reply.value;
}
function patternArgs({ prefix, body }: CodePattern): [string, boolean] {
  if (!/^[A-Za-z0-9_-]+$/.test(prefix)) throw new EvidenceError('INVALID_CODE_PREFIX');
  if (!['digits', 'alphanumeric', 'alnum'].includes(body))
    throw new EvidenceError('INVALID_REQUEST');
  return [prefix, body !== 'digits'];
}

// One active account. Invalidate old results immediately, including in-flight searches.
export async function openEvidenceKit({
  workspace,
  ukrainian = false,
  codePattern,
}: {
  workspace: string;
  /** Enable conservative matching of Ukrainian day inflections. */
  ukrainian?: boolean;
  /** Defaults to the literal INV- prefix and ASCII digits. */
  codePattern?: CodePattern;
}): Promise<EvidenceIndex> {
  if (pending >= maxPending) throw new EvidenceError('BUSY');
  const epoch = ++generation;
  const config = { ...(codePattern ?? defaultCodePattern) };
  const handle = await enqueue(async () => {
    let pattern: [string, boolean];
    try {
      if (workspace.length > 96) throw new EvidenceError('INVALID_WORKSPACE');
      pattern = patternArgs(config);
    } catch (error) {
      await releaseCurrent();
      throw error;
    }
    currentHandle = undefined;
    currentHandle = await request(native.openIndex(workspace, ukrainian, ...pattern));
    return currentHandle;
  });
  let closed = false;
  function check(signal?: AbortSignal) {
    if (closed || epoch !== generation) throw new EvidenceError('CLOSED');
    if (signal?.aborted) throw new EvidenceError('CANCELLED');
  }
  check();
  function run<T>(send: () => Reply<T>, signal?: AbortSignal) {
    if (pending >= maxPending) return Promise.reject(new EvidenceError('BUSY'));
    return enqueue(async () => {
      check(signal);
      const value = await request(send());
      check(signal);
      return value;
    });
  }

  async function apply(changes: readonly Change[]) {
    if (changes.length > 100) throw new EvidenceError('INVALID_REQUEST');
    const batch = changes.map((change, index) => {
      const { id, revision, effectiveFrom } = change;
      if (!Number.isSafeInteger(revision) || revision < 0)
        throw new EvidenceError('INVALID_REVISION', index);
      if (id.length > 96 || (effectiveFrom !== undefined && effectiveFrom.length !== 10))
        throw new EvidenceError('INVALID_DOCUMENT', index);
      if (change.type === 'remove') return { id, revision, section: null, effectiveFrom };
      if (change.type !== 'upsert') throw new EvidenceError('INVALID_DOCUMENT', index);
      const { text, anchor = 'body', code = '' } = change;
      if (text.length > 16384 || anchor.length > 128 || code.length > 128)
        throw new EvidenceError('INVALID_DOCUMENT', index);
      return { id, revision, section: { text, anchor, code }, effectiveFrom };
    });
    await run(() => native.applyChanges(handle, batch));
  }
  function search({ query, code, limit = 5, signal, asOf }: SearchOptions, exact = false) {
    if (
      query.length > 1024 ||
      (code?.length ?? 0) > 128 ||
      !Number.isInteger(limit) ||
      limit < 1 ||
      limit > 25 ||
      (asOf !== undefined && asOf.length !== 10)
    )
      return Promise.reject(new EvidenceError('INVALID_QUERY'));
    return run(() => native.queryIndex(handle, { query, code, limit, asOf, exact }), signal);
  }
  const lookupCode = ({ query, signal, asOf }: Pick<SearchOptions, 'query' | 'signal' | 'asOf'>) =>
    search({ query, signal, asOf, limit: 1 }, true);
  return {
    apply,
    upsert: (document) => apply([{ ...document, type: 'upsert' }]),
    remove: (document) => apply([{ ...document, type: 'remove' }]),
    search: (options) => search(options),
    lookupCode,
    lookupInvoice: lookupCode,
    async verify(queryId, scores) {
      if (
        !Number.isSafeInteger(queryId) ||
        queryId < 0 ||
        scores.length > 25 ||
        !scores.every(Number.isFinite)
      )
        throw new EvidenceError('INVALID_QUERY');
      const copy = [...scores];
      return run(() => native.verify(handle, queryId, copy));
    },
    migrationSkippedCodes: () => run(() => native.migrationSkippedCodes(handle)),
    read(id, asOf) {
      if (!id || id.length > 96) return Promise.reject(new EvidenceError('INVALID_DOCUMENT'));
      if (asOf !== undefined && asOf.length !== 10)
        return Promise.reject(new EvidenceError('INVALID_QUERY'));
      return run(() => native.readRow(handle, id, asOf ?? null));
    },
    async changeCodePattern(pattern) {
      const args = patternArgs(pattern);
      return run(() => native.changeCodePattern(handle, ...args));
    },
    async close() {
      if (closed || epoch !== generation) return;
      closed = true;
      await enqueue(releaseCurrent);
    },
  };
}

export type CandidateScore = { workspace: string; id: string; revision: number; score: number };
export type RankedCitation = Citation & {
  score: number;
  keywordRank: number | null;
  semanticRank: number | null;
};
/** Pure ranking of a trusted active snapshot. Never populate active from model output. */
export async function rankEvidence({
  workspace,
  active,
  keyword,
  semantic,
  limit = 5,
  signal,
}: {
  workspace: string;
  active: StoredRow[];
  keyword: CandidateScore[];
  semantic?: CandidateScore[];
  limit?: number;
  signal?: AbortSignal;
}): Promise<{ status: SearchResult['status']; hits: RankedCitation[] }> {
  if (
    !workspace ||
    workspace.length > 96 ||
    !Number.isInteger(limit) ||
    limit < 1 ||
    limit > 25 ||
    active.length > 64 ||
    keyword.length > 128 ||
    (semantic?.length ?? 0) > 128
  )
    throw new EvidenceError('INVALID_REQUEST');
  const valid = (row: { id: string; revision: number }) =>
    row.id.length <= 96 && Number.isSafeInteger(row.revision) && row.revision >= 0;
  let length = 0;
  for (const row of active) {
    if (
      !valid(row) ||
      !row.section ||
      row.section.anchor.length > 128 ||
      row.section.code.length > 128 ||
      (length += row.section.text.length) > 96000
    )
      throw new EvidenceError('INVALID_DOCUMENT');
  }
  for (const c of [...keyword, ...(semantic ?? [])]) {
    if (!valid(c) || !Number.isFinite(c.score) || c.workspace.length > 96)
      throw new EvidenceError('INVALID_REQUEST');
  }
  if (pending >= maxPending) throw new EvidenceError('BUSY');
  const epoch = generation;
  function check() {
    if (epoch !== generation || signal?.aborted) throw new EvidenceError('CANCELLED');
  }
  check();
  const rows = active.map((row) => ({ ...row, section: row.section && { ...row.section } }));
  const keywords = keyword.map((c) => ({ ...c }));
  const semantics = semantic?.map((c) => ({ ...c })) ?? null;
  return enqueue(async () => {
    check();
    const value = await request(native.rankSnapshot(workspace, rows, keywords, semantics, limit));
    check();
    return value;
  });
}
