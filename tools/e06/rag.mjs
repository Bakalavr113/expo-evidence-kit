// Load the published store directly. The package root also loads React Native hooks.
import { MemoryVectorStore } from './node_modules/react-native-rag/lib/module/vector_stores/memoryVectorStore.js'
import { DatabaseSync } from 'node:sqlite'
import { join } from 'node:path'

// Every vector ties. Correctness must come from the predicate, not a model.
export const vector = Array.from({ length: 384 }, () => 1)
export function memory() {
  return new MemoryVectorStore({
    embeddings: {
      async load() {},
      async unload() {},
      async embed() {
        return vector
      },
    },
  }).load()
}

// Serial acceptance adapter only. An optional application-owned journal replays
// committed documents when a workspace is reopened in a new store.
export function rag(mode, directory) {
  const cache = new Map()
  return async (workspace) => {
    const store = cache.get(workspace) ?? (await memory())
    if (mode === 'cache') cache.set(workspace, store)
    const disk =
      mode === 'rebuild'
        ? new DatabaseSync(join(directory, Buffer.from(workspace).toString('hex') + '.db'))
        : undefined
    disk?.exec(
      'CREATE TABLE IF NOT EXISTS docs(id TEXT PRIMARY KEY, revision INTEGER, code TEXT, quote TEXT)',
    )
    const entry = ({ id, revision, code, quote }) => ({ id, document: quote, metadata: { revision, code } })
    if (disk)
      for (const row of disk.prepare('SELECT * FROM docs WHERE code IS NOT NULL').iterate()) {
        await store.add(entry(row))
      }
    async function write(doc) {
      const { id, revision, code = null, quote = null } = doc
      const old = disk?.prepare('SELECT * FROM docs WHERE id=?').get(id)
      if (old && old.revision > revision) throw Error('stale revision')
      if (old?.revision === revision) {
        if (old.code !== code || old.quote !== quote) throw Error('conflict')
        return
      }
      disk?.prepare('INSERT OR REPLACE INTO docs VALUES(?,?,?,?)').run(id, revision, code, quote)
      await store.delete({ predicate: (row) => row.id === id })
      if (code !== null) await store.add(entry(doc))
    }
    async function lookup(query) {
      const codes = new Set(query.split(/[^\p{L}\p{M}\p{N}_-]+/u).filter((x) => /^INV-[0-9]+$/.test(x)))
      const rows =
        codes.size === 1
          ? await store.query({
              queryText: query,
              nResults: 2,
              predicate: (row) => codes.has(row.metadata.code),
            })
          : []
      if (rows.length !== 1) return { workspace, status: 'insufficient_evidence' }
      const [{ id, document, metadata }] = rows
      return { workspace, status: 'supported', id, revision: metadata.revision, quote: document }
    }
    return {
      upsert: write,
      remove: write,
      search: lookup,
      ask: lookup,
      async close() {
        disk?.close()
        if (mode !== 'cache') await store.unload()
      },
    }
  }
}
