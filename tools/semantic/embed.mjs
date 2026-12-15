// Embed fixtures/semantic.json with a pinned multilingual model (R16, host only).
// Weights download to the transformers cache inside node_modules and are never committed.
import { pipeline } from '@huggingface/transformers'
import { createHash } from 'node:crypto'
import { readFileSync, writeFileSync } from 'node:fs'

const MODEL = 'Xenova/multilingual-e5-small'
const REVISION = '761b726dd34fb83930e26aab4e9ac3899aa1fa78'
const DTYPE = 'q8'
const root = new URL('../../', import.meta.url)
const fixture = JSON.parse(readFileSync(new URL('fixtures/semantic.json', root)))

const extract = await pipeline('feature-extraction', MODEL, { revision: REVISION, dtype: DTYPE })
// E5 expects these prefixes. Mean pooling plus L2 normalization, as in the model card.
async function embed(texts) {
  const output = await extract(texts, { pooling: 'mean', normalize: true })
  return output.tolist().map(v => v.map(x => Number(x.toFixed(6))))
}

const passages = fixture.history.filter(h => !h.deleted)
const passageVectors = await embed(passages.map(p => 'passage: ' + p.text))
const queryVectors = await embed(fixture.queries.map(q => 'query: ' + q.query))
const out = {
  model: MODEL,
  revision: REVISION,
  dtype: DTYPE,
  dimension: passageVectors[0].length,
  passages: Object.fromEntries(passages.map((p, i) => [`${p.workspace}/${p.id}/${p.revision}`, passageVectors[i]])),
  queries: queryVectors,
}
const text = JSON.stringify(out) + '\n'
writeFileSync(new URL('fixtures/semantic-vectors.json', root), text)
console.log('dimension', out.dimension, 'passages', passages.length, 'queries', queryVectors.length,
  'sha256', createHash('sha256').update(text).digest('hex'))
