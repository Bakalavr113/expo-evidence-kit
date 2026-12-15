// Exact top-five search with the sqlite-vec vec0 table, on the same synthetic
// vectors as tools/search.mts and benches/search.rs. Node 22.13+ (node:sqlite).
import { DatabaseSync } from 'node:sqlite'
import { getLoadablePath } from 'sqlite-vec'
import { performance } from 'node:perf_hooks'

function vector(state) {
  return Float32Array.from({ length: 384 }, () => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0
    return (state >>> 16) - 32768
  })
}
function normalize(v) {
  let sum = 0
  for (const x of v) sum += x * x
  const length = Math.sqrt(sum)
  return v.map(x => x / length)
}
const blob = v => new Uint8Array(v.buffer, v.byteOffset, v.byteLength)

const file = process.argv.includes('--disk') ? process.argv[process.argv.indexOf('--disk') + 1] : ':memory:'
const db = new DatabaseSync(file, { allowExtension: true })
db.loadExtension(getLoadablePath())
db.exec(`PRAGMA journal_mode=WAL;
CREATE VIRTUAL TABLE docs USING vec0(id TEXT PRIMARY KEY, embedding float[384] distance_metric=cosine);`)
const insert = db.prepare('INSERT INTO docs(id, embedding) VALUES (?, ?)')
const knn = db.prepare('SELECT id, distance FROM docs WHERE embedding MATCH ? AND k = 5 ORDER BY distance')

let next = 1
for (const count of [1000, 10000, 100000, 250000]) {
  const start = performance.now()
  db.exec('BEGIN')
  for (; next <= count; next++) insert.run(String(next).padStart(6, '0'), blob(normalize(vector(next))))
  db.exec('COMMIT')
  console.error(`ingest ${count} ${(performance.now() - start).toFixed(1)} ms`)
  for (let i = 0; i < 105; i++) {
    const query = blob(normalize(vector(1_000_000 + i)))
    const t = performance.now()
    // vec0 allows only ORDER BY distance; break equal-distance ties by ID here.
    const rows = knn.all(query).sort((a, b) => a.distance - b.distance || (a.id < b.id ? -1 : 1))
    const ms = performance.now() - t
    if (i >= 5) console.log(count, i, ms.toFixed(6), JSON.stringify(rows.map(r => r.id)), JSON.stringify(rows.map(r => 1 - r.distance)))
  }
}
