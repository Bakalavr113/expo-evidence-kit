import native, { type Reply } from './ExpoEvidenceKitModule';
import { type CodePattern, defaultCodePattern } from './codePattern';
import { EvidenceError, request } from './request';

export { EvidenceError };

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
export type MissingChunk = {
  id: string;
  revision: number;
  anchor: string;
  start: number;
  end: number;
  quote: string;
};
export type VectorUpdate = Omit<MissingChunk, 'quote'> & { vector: readonly number[] };
export type Citation = {
  keywordRank?: number;
  semanticRank?: number;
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
export type WriteOptions = {
  /** Cancel revisions scheduled for a later date instead of failing with SCHEDULED_CONFLICT. */
  supersedeScheduled?: boolean;
};
/**
 * Decides whether reranker scores support an answer. `score` needs the best score to reach
 * the threshold, `margin` its lead over the second. Calibrate it for one reranker.
 */
export type Gate = { reranker: string; kind: 'score' | 'margin'; threshold: number };
/**
 * `supported` means one exact code match or an accepted `verify`. `candidates` are related
 * text that nothing has verified. Never present them as an answer.
 */
export type SearchResult =
  | { status: 'supported'; reason: 'exact_code' | 'verified'; hits: Citation[] }
  | {
      status: 'insufficient_evidence';
      hits: Citation[];
      excludedDeleted?: number;
      excludedSuperseded?: number;
      /** Active documents sharing the requested code, when there is more than one. */
      ambiguousDocuments?: number;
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
  /** Chunks in force on the date that still need an embedding, at most 100 per call. */
  missingVectors(limit: number, asOf?: string): Promise<MissingChunk[]>;
  /** All or nothing. An unusable update fails with INVALID_DOCUMENT and its index. */
  setVectors(updates: readonly VectorUpdate[]): Promise<void>;
  /** Up to five unverified candidates, unless the query names one exact code. */
  hybrid(
    options: SearchOptions & { vector?: readonly number[]; wait?: boolean }
  ): Promise<SearchResult>;
  /** Imported v1 sections retained without a nonmatching code. */
  migrationSkippedCodes(): Promise<number>;
  read(id: string, asOf?: string): Promise<StoredRow | null>;
  apply(changes: readonly Change[], options?: WriteOptions): Promise<void>;
  /**
   * Permanently erase revisions that cannot be in force on or after the date (YYYY-MM-DD).
   * Queries for earlier dates then fail with HISTORY_COMPACTED. Returns the number erased.
   */
  compact(asOf: string): Promise<number>;
  /** Delete the original files kept after a v1 import. Returns whether any existed. */
  deleteV1Archive(): Promise<boolean>;
  /**
   * Apply the workspace gate to one score per candidate, in hit order. Returns the single
   * supported citation or `insufficient_evidence`, and unchanged candidates without a gate.
   * A write, another workspace or 32 newer searches retire the ID with CLOSED.
   */
  verify(queryId: number, scores: readonly number[]): Promise<SearchResult>;
  upsert(document: EvidenceDocument, options?: WriteOptions): Promise<void>;
  remove(
    document: Pick<EvidenceDocument, 'id' | 'revision' | 'effectiveFrom'>,
    options?: WriteOptions
  ): Promise<void>;
  /** Sources containing every word, as unverified candidates. */
  search(options: SearchOptions): Promise<SearchResult>;
  /** Return one unambiguous active document matching the workspace pattern. */
  lookupCode(options: Pick<SearchOptions, 'query' | 'signal' | 'asOf'>): Promise<SearchResult>;
  /** Remove nonmatching code postings atomically. Returns the removed posting count. */
  changeGate(gate: Gate | null): Promise<void>;
  changeEmbeddingModel(embedding: { model: string; dimension: number }): Promise<number>;
  changeCodePattern(pattern: CodePattern): Promise<number>;
  close(): Promise<void>;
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
  embedding,
  gate,
}: {
  workspace: string;
  /** Enable conservative matching of Ukrainian day inflections. */
  ukrainian?: boolean;
  /** Defaults to the literal INV- prefix and ASCII digits. */
  codePattern?: CodePattern;
  embedding?: { model: string; dimension: number };
  /** Stored on first use. Opening with another gate fails with CONFIG_MISMATCH. */
  gate?: Gate;
}): Promise<EvidenceIndex> {
  if (pending >= maxPending) throw new EvidenceError('BUSY');
  let vectors = embedding && { model: embedding.model, dimension: embedding.dimension };
  const decision = gate && { ...gate };
  const epoch = ++generation;
  const config = { ...(codePattern ?? defaultCodePattern) };
  const handle = await enqueue(async () => {
    let pattern: [string, boolean];
    try {
      if (workspace.length > 96) throw new EvidenceError('INVALID_WORKSPACE');
      pattern = patternArgs(config);
      if (
        vectors &&
        (!vectors.model.trim() ||
          !Number.isSafeInteger(vectors.dimension) ||
          vectors.dimension < 1 ||
          vectors.dimension > 2147483647)
      )
        throw new EvidenceError('INVALID_REQUEST');
      if (
        decision &&
        (!decision.reranker.trim() ||
          !['score', 'margin'].includes(decision.kind) ||
          !Number.isFinite(decision.threshold))
      )
        throw new EvidenceError('INVALID_REQUEST');
    } catch (error) {
      await releaseCurrent();
      throw error;
    }
    currentHandle = undefined;
    currentHandle = await request(
      native.openIndex(workspace, {
        ukrainian,
        prefix: pattern[0],
        alphanumeric: pattern[1],
        ...vectors,
        ...(decision && {
          reranker: decision.reranker,
          margin: decision.kind === 'margin',
          threshold: decision.threshold,
        }),
      })
    );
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

  async function apply(
    changes: readonly Change[],
    { supersedeScheduled = false }: WriteOptions = {}
  ) {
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
    await run(() => native.applyChanges(handle, batch, supersedeScheduled));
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
    async missingVectors(limit, asOf) {
      if (!Number.isInteger(limit) || limit < 0 || limit > 100)
        throw new EvidenceError('INVALID_REQUEST');
      if (asOf !== undefined && asOf.length !== 10) throw new EvidenceError('INVALID_QUERY');
      return run(() => native.missingVectors(handle, limit, asOf ?? null));
    },
    async setVectors(updates) {
      if (updates.length > 100) throw new EvidenceError('INVALID_REQUEST');
      const batch = updates.map(({ id, revision, anchor, start, end, vector }, index) => {
        if (
          ![revision, start, end].every((n) => Number.isSafeInteger(n) && n >= 0) ||
          vector.length !== vectors?.dimension ||
          !vector.every(Number.isFinite)
        )
          throw new EvidenceError('INVALID_DOCUMENT', index);
        return { id, revision, anchor, start, end, vector: [...vector] };
      });
      return run(() => native.setVectors(handle, batch));
    },
    async hybrid({ query, code, limit = 5, asOf, signal, vector, wait = true }) {
      if (
        !Number.isInteger(limit) ||
        limit < 1 ||
        limit > 25 ||
        query.length > 1024 ||
        (code?.length ?? 0) > 128 ||
        (asOf !== undefined && asOf.length !== 10) ||
        (vector && (vector.length !== vectors?.dimension || !vector.every(Number.isFinite)))
      )
        throw new EvidenceError('INVALID_QUERY');
      const copy = vector ? [...vector] : null;
      // Each native attempt releases the session locks and JS queue before retrying.
      const options = { query, code, limit, asOf, exact: false };
      for (;;) {
        const result = await run<SearchResult | null>(async () => {
          const reply = await native.hybrid(handle, options, copy);
          if (wait && copy && 'error' in reply && reply.error === 'BUSY') return { value: null };
          return reply;
        }, signal);
        if (result !== null) return result;
        await new Promise((resolve) => setTimeout(resolve, 16));
      }
    },
    upsert: (document, options) => apply([{ ...document, type: 'upsert' }], options),
    remove: (document, options) => apply([{ ...document, type: 'remove' }], options),
    async compact(asOf) {
      if (asOf.length !== 10) throw new EvidenceError('INVALID_QUERY');
      return run(() => native.compact(handle, asOf));
    },
    deleteV1Archive: () => run(() => native.deleteV1Archive(handle)),
    search: (options) => search(options),
    lookupCode,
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
    async changeGate(gate) {
      const next = gate && { ...gate };
      if (
        next &&
        (!next.reranker.trim() ||
          !['score', 'margin'].includes(next.kind) ||
          !Number.isFinite(next.threshold))
      )
        throw new EvidenceError('INVALID_REQUEST');
      return run(() =>
        native.changeGate(
          handle,
          next?.reranker ?? null,
          next?.kind === 'margin',
          next?.threshold ?? 0
        )
      );
    },
    async changeEmbeddingModel({ model, dimension }) {
      if (
        !model.trim() ||
        !Number.isSafeInteger(dimension) ||
        dimension < 1 ||
        dimension > 2147483647
      )
        throw new EvidenceError('INVALID_REQUEST');
      return run(async () => {
        const reply = await native.changeEmbeddingModel(handle, model, dimension);
        if ('value' in reply) vectors = { model, dimension };
        return reply;
      });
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
