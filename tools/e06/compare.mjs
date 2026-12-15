import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { DatabaseSync } from 'node:sqlite'
import { runCases } from '../acceptance/runner.mts'
import { desktopSQLite } from '../acceptance/sqlite.mts'
import { filename } from '../../packages/expo-evidence-kit/example/sqliteAdapter.ts'
import { memory, vector, rag } from './rag.mjs'

const root = fileURLToPath(new URL('../../', import.meta.url))
const dir = mkdtempSync(join(tmpdir(), 'e06-'))
const timings = []
const fixtures = {}
const id = (i) => String(i).padStart(6, '0')
const stats = (engine, size, kind, times) => {
  times.sort((a, b) => a - b)
  timings.push({
    engine,
    size,
    kind,
    samples: times.length,
    p50us: times[Math.ceil(times.length * 0.5) - 1],
    p95us: times[Math.ceil(times.length * 0.95) - 1],
  })
}
async function acceptance() {
  await assert.rejects(runCases(rag('fresh', dir)), /step 4 hotel search/)
  fixtures.fresh = 'first mismatch at step 4, missing hotel document'
  for (const mode of ['cache', 'rebuild', 'sqlite']) {
    const open = mode === 'sqlite' ? desktopSQLite(dir) : rag(mode, dir)
    fixtures[mode] = await runCases(open)
  }
  // No retained store or adapter across this boundary.
  const reopened = await rag('rebuild', dir)('hotel')
  try {
    await assert.rejects(
      reopened.upsert({ id: 'terms', revision: 2, quote: 'old', code: 'INV-418' }),
      /stale/,
    )
    assert.equal((await reopened.ask('INV-418')).status, 'insufficient_evidence')
    await reopened.upsert({ id: 'duplicate', revision: 1, quote: 'conflict', code: 'INV-4180' })
    assert.equal((await reopened.ask('INV-4180')).status, 'insufficient_evidence')
  } finally {
    await reopened.close()
  }
}

async function compare() {
  const output = execFileSync('cargo', ['run', '--quiet', '--release', '--locked', '--example', 'e06'], {
    cwd: join(root, 'rust'),
    encoding: 'utf8',
  })
  for (const line of output.trim().split('\n')) {
    const [size, kind, median, p95] = line.split(' ')
    timings.push({
      engine: 'rust',
      size: +size,
      kind,
      samples: 50,
      p50us: +median / 1000,
      p95us: +p95 / 1000,
    })
  }
  const open = desktopSQLite(dir)
  const store = await memory()
  let previous = 0
  for (const size of [1000, 10000, 100000]) {
    const data = await open('bench')
    for (let i = previous; i < size; i += 100) {
      const docs = Array.from({ length: 100 }, (_, j) => ({
        id: id(i + j),
        revision: 1,
        code: 'INV-' + (i + j),
        quote: 'payment due in 14 days for contract' + (i + j),
      }))
      await data.batch(docs)
      for (const doc of docs)
        await store.add({ id: doc.id, document: doc.quote, metadata: { code: doc.code }, embedding: vector })
    }
    await data.close()
    previous = size
    const db = new DatabaseSync(join(dir, filename('bench')))
    const code = db.prepare('SELECT id FROM docs WHERE code=? ORDER BY id LIMIT 2')
    const terms = db.prepare(
      'SELECT d.id FROM terms JOIN docs d ON d.rowid=terms.rowid WHERE terms MATCH ? AND d.quote IS NOT NULL ORDER BY bm25(terms),d.id LIMIT 5',
    )
    for (const kind of ['code', 'rare', 'common', 'missing']) {
      const exact = kind === 'code' || kind === 'missing'
      for (const engine of exact ? ['sqlite', 'ragPredicate'] : ['sqlite']) {
        const times = []
        for (let j = 0; j < 55; j++) {
          const i = (j * 7919 + 418) % size
          const query =
            kind === 'code'
              ? 'INV-' + i
              : kind === 'rare'
                ? '"contract' + i + '"'
                : kind === 'common'
                  ? '"payment"'
                  : 'INV-' + (size + i)
          const begin = process.hrtime.bigint()
          const rows =
            engine === 'sqlite'
              ? (exact ? code : terms).all(query)
              : await store.query({
                  queryEmbedding: vector,
                  nResults: 2,
                  predicate: (r) => r.metadata.code === query,
                })
          const ids = rows.map((row) => row.id)
          const elapsed = Number(process.hrtime.bigint() - begin) / 1000
          assert.deepEqual(
            ids,
            kind === 'common' ? [0, 1, 2, 3, 4].map(id) : kind === 'missing' ? [] : [id(i)],
          )
          if (j >= 5) times.push(elapsed)
        }
        stats(engine, size, kind, times)
      }
    }
    db.close()
  }
  await store.unload()
}
try {
  await acceptance()
  await compare()
  const glue = readFileSync(new URL('./rag.mjs', import.meta.url), 'utf8')
    .split('\n')
    .filter((l) => l.trim() && !l.trim().startsWith('//')).length
  console.log(
    JSON.stringify(
      {
        synthetic: true,
        node: process.version,
        sqlite: process.versions.sqlite,
        rag: '0.11.0',
        glue,
        fixtures,
        timings,
      },
      null,
      2,
    ),
  )
} finally {
  rmSync(dir, { recursive: true, force: true })
}
