import { defaultCodePattern, matchesCode, type CodePattern } from '../src/codePattern.ts';
import type { Adapter, Invoice, Result, Revision } from '../../../tools/acceptance/contract.mts';

type Param = string | number | null;
export interface Connection {
  execAsync(sql: string): Promise<void>;
  runAsync(sql: string, params: Param[]): Promise<unknown>;
  getAllAsync<T>(sql: string, params: Param[]): Promise<T[]>;
  closeAsync(): Promise<void>;
}

export type LibraryRow = Revision & {
  code: string | null;
  quote: string | null;
  anchor: string | null;
};
export interface SQLiteIndex extends Adapter {
  rows(ids: string[]): Promise<LibraryRow[]>;
  seed(rows: LibraryRow[]): Promise<void>;
  save(row: LibraryRow): Promise<void>;
  batch(rows: Invoice[]): Promise<void>;
  keywords(query: string, limit?: number): Promise<Invoice[]>;
  bytes(): Promise<number>;
}

// A single SQL statement commits a batch, including all FTS changes. Never REPLACE
// a row: an UPSERT preserves its rowid and invokes the update trigger.
const schema = (library: boolean) => `
PRAGMA journal_mode=WAL;
PRAGMA cache_size=-2048;
CREATE TABLE IF NOT EXISTS docs (
  rowid INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, revision INTEGER NOT NULL, code TEXT, quote TEXT${library ? ', anchor TEXT' : ''}
);
CREATE INDEX IF NOT EXISTS by_code ON docs(code, id);
CREATE VIRTUAL TABLE IF NOT EXISTS terms USING fts5(quote,content='docs',content_rowid='rowid');
CREATE TRIGGER IF NOT EXISTS revisions BEFORE UPDATE ON docs BEGIN
  SELECT CASE
    WHEN new.revision < old.revision THEN RAISE(ABORT,'stale revision')
    WHEN new.revision = old.revision AND (new.code IS NOT old.code OR new.quote IS NOT old.quote${library ? ' OR new.anchor IS NOT old.anchor' : ''})
      THEN RAISE(ABORT,'revision conflict')
    WHEN new.revision = old.revision THEN RAISE(IGNORE)
  END;
END;
CREATE TRIGGER IF NOT EXISTS added AFTER INSERT ON docs WHEN new.quote IS NOT NULL BEGIN
  INSERT INTO terms(rowid,quote) VALUES(new.rowid,new.quote);
END;
CREATE TRIGGER IF NOT EXISTS changed AFTER UPDATE ON docs BEGIN
  INSERT INTO terms(terms,rowid,quote) SELECT 'delete',old.rowid,old.quote WHERE old.quote IS NOT NULL;
  INSERT INTO terms(rowid,quote) SELECT new.rowid,new.quote WHERE new.quote IS NOT NULL;
END;`;

function valid(value: string, max: number) {
  return (
    typeof value === 'string' &&
    value.length <= max &&
    value.trim().length > 0 &&
    !/[\uD800-\uDFFF\0]/u.test(value)
  );
}

export function filename(workspace: string) {
  if (!valid(workspace, 96)) throw Error('invalid workspace');
  const bytes = new TextEncoder().encode(workspace);
  if (bytes.length > 96) throw Error('invalid workspace');
  return 'e05-' + Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('') + '.db';
}

export function sqliteAdapter(connect: (file: string) => Promise<Connection>, library = false) {
  let epoch = 0;
  let active: Connection | undefined;
  let tail = Promise.resolve();
  let pending = 0;
  // Bound retained payloads as well as jobs. A batch can contain 100 large quotes.
  let queuedUnits = 0;
  function queue<T>(job: () => Promise<T>) {
    pending++;
    const next = tail.then(job).finally(() => {
      pending--;
    });
    tail = next.then(
      () => {},
      () => {}
    );
    return next;
  }

  return async (
    workspace: string,
    pattern: CodePattern = defaultCodePattern
  ): Promise<SQLiteIndex> => {
    const file = (library ? 'library-v1-' : '') + filename(workspace);
    if (pending >= 32) throw Error('busy');
    const token = ++epoch;
    const check = () => {
      if (token !== epoch) throw Error('closed');
    };
    const db = await queue(async () => {
      check();
      await active?.closeAsync();
      active = undefined;
      const connection = await connect(file);
      try {
        await connection.execAsync(schema(library));
        check();
        active = connection;
        return connection;
      } catch (error) {
        await connection.closeAsync();
        throw error;
      }
    });

    function run<T>(job: () => Promise<T>) {
      if (pending >= 32) return Promise.reject(new Error('busy'));
      return queue(async () => {
        check();
        const value = await job();
        check();
        return value;
      });
    }

    async function write(rows: Invoice[], remove: false): Promise<void>;
    async function write(rows: Revision[], remove: true): Promise<void>;
    async function write(rows: Revision[], remove: boolean) {
      if (library || !rows.length || rows.length > 100) throw Error('invalid batch');
      const params: Param[] = [];
      for (const row of rows) {
        const { id, revision } = row;
        if (!valid(id, 96) || !Number.isSafeInteger(revision) || revision < 0)
          throw Error('invalid revision or id');
        if (remove) {
          params.push(id, revision, null, null);
        } else {
          const { code, quote } = row as Invoice;
          if (!valid(code, 128) || !matchesCode(pattern, code) || !valid(quote, 16384))
            throw Error('invalid code or quote');
          params.push(id, revision, code, quote);
        }
      }
      const units = params.reduce<number>(
        (total, p) => total + (typeof p === 'string' ? p.length : 0),
        0
      );
      if (queuedUnits + units > 2 * 1024 * 1024) throw Error('busy');
      queuedUnits += units;
      try {
        const values = rows.map(() => '(?,?,?,?)').join(',');
        await run(() =>
          db.runAsync(
            `INSERT INTO docs(id,revision,code,quote) VALUES ${values}
        ON CONFLICT(id) DO UPDATE SET revision=excluded.revision,code=excluded.code,quote=excluded.quote`,
            params
          )
        );
      } finally {
        queuedUnits -= units;
      }
    }

    async function lookup(query: string): Promise<Result> {
      if (!valid(query, 1024)) throw Error('invalid query');
      const codes = new Set(
        query.split(/[^\p{L}\p{N}\p{M}_-]+/u).filter((s) => matchesCode(pattern, s))
      );
      return run(async () => {
        const rows =
          codes.size === 1
            ? await db.getAllAsync<Revision & { quote: string }>(
                'SELECT id,revision,quote FROM docs WHERE code=? LIMIT 2',
                [Array.from(codes)[0]]
              )
            : [];
        return rows.length === 1
          ? { workspace, status: 'supported', ...rows[0] }
          : { workspace, status: 'insufficient_evidence' };
      });
    }

    async function sections(rows: LibraryRow[], seed: boolean) {
      if (!library || !rows.length || rows.length > 64) throw Error('invalid library batch');
      const params: Param[] = [];
      for (const { id, revision, anchor, code, quote } of rows) {
        if (
          !valid(id, 96) ||
          !Number.isSafeInteger(revision) ||
          revision < 0 ||
          (quote === null
            ? anchor !== null || code !== null
            : !valid(quote, 16384) || !anchor || !valid(anchor, 128) || !code || !valid(code, 128))
        )
          throw Error('invalid section');
        params.push(id, revision, code, quote, anchor);
      }
      const action = seed
        ? 'NOTHING'
        : 'UPDATE SET revision=excluded.revision,code=excluded.code,quote=excluded.quote,anchor=excluded.anchor';
      await run(() =>
        db.runAsync(
          `INSERT INTO docs(id,revision,code,quote,anchor) VALUES ${rows.map(() => '(?,?,?,?,?)').join(',')} ON CONFLICT(id) DO ${action}`,
          params
        )
      );
    }
    return {
      async rows(ids) {
        if (!library || !ids.length || ids.length > 64 || ids.some((id) => !valid(id, 96)))
          throw Error('invalid ids');
        return run(() =>
          db.getAllAsync<LibraryRow>(
            `SELECT id,revision,code,quote,anchor FROM docs WHERE id IN (${ids.map(() => '?').join(',')}) ORDER BY id`,
            ids
          )
        );
      },
      seed: (rows) => sections(rows, true),
      save: (row) => sections([row], false),
      upsert: (doc) => write([doc], false),
      batch: (rows) => write(rows, false),
      remove: (row) => write([row], true),
      search: lookup,
      ask: lookup,
      async keywords(query, limit = 5) {
        if (!valid(query, 1024) || !Number.isInteger(limit) || limit < 1 || limit > 50)
          throw Error('invalid query or limit');
        const literal = '"' + query.replace(/"/g, '""') + '"';
        return run(() =>
          db.getAllAsync<Invoice>(
            `SELECT d.id,d.revision,d.code,d.quote
          FROM terms JOIN docs d ON d.rowid=terms.rowid WHERE terms MATCH ? AND d.quote IS NOT NULL
          ORDER BY bm25(terms),d.id LIMIT ?`,
            [literal, limit]
          )
        );
      },
      bytes: () =>
        run(
          async () =>
            (
              await db.getAllAsync<{ size: number }>(
                'SELECT page_count*page_size AS size FROM pragma_page_count,pragma_page_size',
                []
              )
            )[0].size
        ),
      async close() {
        if (token !== epoch) return;
        ++epoch;
        await queue(async () => {
          await db.closeAsync();
          active = undefined;
        });
      },
    };
  };
}
