import { DatabaseSync } from 'node:sqlite'
import { join } from 'node:path'
import type { Open, Revision, Result } from './contract.mts'

function validText(value: string) {
  return value.trim().length > 0 && !/[\uD800-\uDFFF\0]/u.test(value)
}

// Desktop test oracle only. All operations use a single writer.
export function reference(directory: string): Open {
  return async workspace => {
    // Node replaces isolated surrogates with U+FFFD during UTF-8 conversion.
    if (!validText(workspace)) throw Error('invalid workspace')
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
      if (!validText(id)) throw Error('invalid document ID')
      if (code !== null && (!/^INV-[0-9]+$/.test(code) || !quote || !validText(quote))) {
        throw Error('invalid invoice')
      }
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
      const codes = new Set(query.match(/(?<![\p{L}\p{N}\p{M}_-])INV-[0-9]+(?![\p{L}\p{N}\p{M}_-])/gu))
      const [code] = codes
      const rows = codes.size === 1
        ? db.prepare('SELECT * FROM docs WHERE code = ? LIMIT 2').all(code)
        : []
      // Never pick an arbitrary quote when multiple active documents share a code.
      const row = rows.length === 1 ? rowOf(rows[0]) : undefined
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
