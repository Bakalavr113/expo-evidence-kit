// Node 22.13 with --experimental-strip-types. Mirrors benches/search.rs.
import { performance } from 'node:perf_hooks'

type Row = { id: string, values: Float32Array }
type Hit = { document: string, workspace: string, revision: number, score: number }

function vector(state: number): Float32Array {
  return Float32Array.from({ length: 384 }, () => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0
    return (state >>> 16) - 32768
  })
}

function dot(a: Float32Array, b: Float32Array): number {
  if (!a.length || a.length !== b.length) throw Error('invalid dimensions')
  let sum = 0
  for (let i = 0; i < a.length; i++) sum += a[i] * b[i]
  return sum
}

function normalize(v: Float32Array): Float32Array {
  const length = Math.sqrt(dot(v, v))
  if (!Number.isFinite(length)) throw Error('nonfinite')
  if (!length) throw Error('zero vector')
  return v.map(x => x / length)
}

// All rows belong to one workspace and are active in ascending ID order.
function search(rows: Row[], query: Float32Array): Hit[] {
  const q = normalize(query)
  const best: Hit[] = []
  for (const row of rows) {
    const score = Math.max(-1, Math.min(1, dot(row.values, q)))
    if (best.length === 5 && score <= best[4].score) continue
    let lo = 0, hi = best.length
    while (lo < hi) {
      const mid = (lo + hi) >>> 1
      if (best[mid].score >= score) lo = mid + 1
      else hi = mid
    }
    if (lo < 5) {
      if (best.length === 5) best.pop()
      best.splice(lo, 0, { document: row.id, workspace: 'hotel', revision: 1, score })
    }
  }
  return best
}

const scale = process.argv.includes('--scale')
const rows: Row[] = []
const query = vector(0)
for (const count of [1000, 10000, 100000, 250000]) {
  if (!scale && count === 250000) break
  for (let i = rows.length + 1; i <= count; i++) {
    rows.push({ id: String(i).padStart(6, '0'), values: normalize(vector(i)) })
  }
  const samples: number[] = []
  for (let i = 0; i < 105; i++) {
    const input = scale ? vector(1_000_000 + i) : query
    const start = performance.now()
    const hits = search(rows, input)
    const ms = performance.now() - start
    if (i >= 5) samples.push(ms)
    if (scale && i >= 5) console.log(count, i, ms.toFixed(6), JSON.stringify(hits.map(h => h.document)), JSON.stringify(hits.map(h => h.score)))
    if (!scale && i === 104) console.log(count, JSON.stringify(hits.map(h => h.document)).replaceAll(',', ', '))
  }
  if (scale) continue
  samples.sort((a, b) => a - b)
  console.log('p50', samples[49].toFixed(4), 'p95', samples[94].toFixed(4), 'ms')
}
