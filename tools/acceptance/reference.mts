import { DatabaseSync } from 'node:sqlite'
import { join } from 'node:path'
import type { Open, Revision, Result } from './contract.mts'

// Desktop test oracle only. All operations use a single writer.
export function reference(directory: string): Open {
  return async workspace => {
    const filename = Buffer.from(workspace).toString('hex') + '.db'
    const db = new DatabaseSync(join(directory, filename))
    db.exec(`CREATE TABLE IF NOT EXISTS docs (
      id TEXT PRIMARY KEY, revision INTEGER NOT NULL, code TEXT, quote TEXT
    ) STRICT;
    CREATE INDEX IF NOT EXISTS by_code ON docs(code, id)`)

    function rowOf(value: unknown) {
      if (value === undefined) return undefined
      if (!value || typeof value !== 'object' ||
          !('id' in value && typeof value.id === 'string') ||
          !('revision' in value && typeof value.revision === 'number') ||
          !('code' in value && (typeof value.code === 'string' || value.code === null)) ||
          !('quote' in value && (typeof value.quote === 'string' || value.quote === null))) {
        throw Error('unexpected document row')
      }
      return { id: value.id, revision: value.revision, code: value.code, quote: value.quote }
    }

    function write({ id, revision }: Revision, code: string | null, quote: string | null) {
      if (!Number.isSafeInteger(revision) || revision < 0) throw Error('invalid revision')
      const old = rowOf(db.prepare('SELECT * FROM docs WHERE id = ?').get(id))
      if (old && old.revision > revision) throw Error('stale revision')
      if (old?.revision === revision) {
        if (old.code !== code || old.quote !== quote) throw Error('revision conflict')
        return
      }
      db.prepare('INSERT OR REPLACE INTO docs VALUES (?, ?, ?, ?)').run(id, revision, code, quote)
    }

    async function lookup(query: string): Promise<Result> {
      const codes = new Set(query.match(/(?<![\p{L}\p{N}_-])INV-[0-9]+(?![\p{L}\p{N}_-])/gu))
      const [code] = codes
      const row = codes.size === 1
        ? rowOf(db.prepare('SELECT * FROM docs WHERE code = ? ORDER BY id LIMIT 1').get(code))
        : undefined
      if (!row || row.quote === null) return { workspace, status: 'insufficient_evidence' }
      return { workspace, status: 'supported', id: row.id,
        revision: row.revision, quote: row.quote }
    }

    return {
      async upsert(doc) { write(doc, doc.code, doc.quote) },
      async remove(key) { write(key, null, null) },
      search: lookup,
      ask: lookup,
      async close() { db.close() },
    }
  }
}
