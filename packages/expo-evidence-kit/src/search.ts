import native from './ExpoEvidenceKitModule';
import type { CodePattern } from './codePattern';

export type { CodePattern } from './codePattern';
export { defaultCodePattern } from './codePattern';

export type EvidenceDocument = {
  id: string;
  revision: number;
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
export type SearchResult = { status: 'supported' | 'insufficient_evidence'; hits: Citation[] };
export type SearchOptions = { query: string; code?: string; limit?: number; signal?: AbortSignal };
export type StoredRow = {
  id: string;
  revision: number;
  section: { code: string; anchor: string; text: string } | null;
};
export interface EvidenceIndex {
  /** Imported v1 sections retained without a nonmatching code. */
  migrationSkippedCodes(): Promise<number>;
  read(id: string): Promise<StoredRow | null>;
  upsert(document: EvidenceDocument): Promise<void>;
  remove(document: Pick<EvidenceDocument, 'id' | 'revision'>): Promise<void>;
  search(options: SearchOptions): Promise<SearchResult>;
  /** Return one unambiguous active document matching the workspace pattern. */
  lookupCode(options: Pick<SearchOptions, 'query' | 'signal'>): Promise<SearchResult>;
  /** Remove nonmatching code postings atomically. Returns the removed posting count. */
  changeCodePattern(pattern: CodePattern): Promise<number>;
  /** Compatibility alias for lookupCode. */
  lookupInvoice(options: Pick<SearchOptions, 'query' | 'signal'>): Promise<SearchResult>;
  close(): Promise<void>;
}

export class EvidenceError extends Error {
  constructor(public readonly code: string) {
    super(code);
  }
}

let generation = 0;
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
async function request<T>(body: object): Promise<T> {
  const reply = JSON.parse(await native.searchRequest(JSON.stringify(body)));
  if (reply.error) throw new EvidenceError(reply.error);
  return reply.value;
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
  if (workspace.length > 96) throw new EvidenceError('INVALID_WORKSPACE');
  const pattern = codePattern === undefined ? undefined : { ...codePattern };
  const epoch = ++generation;
  const handle = await enqueue(() =>
    request<number>({
      op: 'open',
      workspace,
      ...(ukrainian ? { ukrainian: true } : {}),
      ...(pattern && { codePattern: pattern }),
    })
  );
  let closed = false;
  function check(signal?: AbortSignal) {
    if (closed || epoch !== generation) throw new EvidenceError('CLOSED');
    if (signal?.aborted) throw new EvidenceError('CANCELLED');
  }
  check();
  function run<T>(body: object, signal?: AbortSignal) {
    if (pending >= maxPending) return Promise.reject(new EvidenceError('BUSY'));
    return enqueue(async () => {
      check(signal);
      const value = await request<T>({ ...body, handle });
      check(signal);
      return value;
    });
  }
  return {
    migrationSkippedCodes() {
      return run<number>({ op: 'migration' });
    },
    read(id) {
      if (!id || id.length > 96) return Promise.reject(new EvidenceError('INVALID_DOCUMENT'));
      return run<StoredRow | null>({ op: 'read', id });
    },
    async upsert({ id, revision, text, code = '', anchor = 'body' }) {
      if (!Number.isSafeInteger(revision) || revision < 0)
        throw new EvidenceError('INVALID_REVISION');
      // Cheap UTF-16 bounds before retaining payloads in the queue. Rust checks UTF-8 bytes.
      if (id.length > 96 || text.length > 16384 || anchor.length > 128 || code.length > 128)
        throw new EvidenceError('INVALID_DOCUMENT');
      await run({ op: 'upsert', id, revision, section: { text, code, anchor } });
    },
    async remove({ id, revision }) {
      if (!Number.isSafeInteger(revision) || revision < 0)
        throw new EvidenceError('INVALID_REVISION');
      if (id.length > 96) throw new EvidenceError('INVALID_DOCUMENT');
      await run({ op: 'remove', id, revision });
    },
    search({ query, code, limit = 5, signal }) {
      if (query.length > 1024 || (code?.length ?? 0) > 128)
        return Promise.reject(new EvidenceError('INVALID_QUERY'));
      return run<SearchResult>({ op: 'search', query, code, limit }, signal);
    },
    changeCodePattern(pattern) {
      return run<number>({ op: 'changeCodePattern', codePattern: { ...pattern } });
    },
    lookupCode({ query, signal }) {
      if (query.length > 1024) return Promise.reject(new EvidenceError('INVALID_QUERY'));
      return run<SearchResult>({ op: 'lookupCode', query }, signal);
    },
    lookupInvoice({ query, signal }) {
      if (query.length > 1024) return Promise.reject(new EvidenceError('INVALID_QUERY'));
      return run<SearchResult>({ op: 'invoice', query }, signal);
    },
    async close() {
      if (closed || epoch !== generation) return;
      closed = true;
      await enqueue(() => request({ op: 'close', handle }));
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
  const body = JSON.stringify({ op: 'rank', workspace, active, keyword, semantic, limit });
  if (body.length > 512 * 1024) throw new EvidenceError('INVALID_REQUEST');
  return enqueue(async () => {
    check();
    const reply = JSON.parse(await native.searchRequest(body));
    check();
    if (reply.error) throw new EvidenceError(reply.error);
    return reply.value;
  });
}
