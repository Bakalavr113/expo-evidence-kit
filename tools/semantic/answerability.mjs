// Stage 1 of the answerability study (decision 020). Host only.
//
// Retrieval is exact cosine over the active passages of the query's own workspace,
// exactly as Snapshot::search ranks them. Each gate then decides whether the top
// passage is shown as supported evidence or the app answers "no current source".
// Thresholds are chosen on the calibration split and reported on the test split.
//
// node tools/semantic/embed.mjs && node tools/semantic/answerability.mjs
import { AutoTokenizer, AutoModelForSequenceClassification } from '@huggingface/transformers'
import * as ort from 'onnxruntime-node'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const root = new URL('../../', import.meta.url)
const fixture = JSON.parse(readFileSync(new URL('fixtures/semantic.json', root)))
const vectors = JSON.parse(readFileSync(new URL('fixtures/semantic-vectors.json', root)))
const K = 5

const RERANKERS = [
  {
    name: 'mmarco-mMiniLMv2-L12 (int8, ~119 MB)',
    id: 'cross-encoder/mmarco-mMiniLMv2-L12-H384-v1',
    revision: '1427fd652930e4ba29e8149678df786c240d8825',
    options: { dtype: 'fp32', model_file_name: 'model_qint8_arm64' },
  },
  {
    name: 'multilingual-reranker-small mmBERT (int8, ~268 MB)',
    id: 'Horizon-Labs/multilingual-reranker-small',
    revision: '71cee4be46041e0d204350b57189e5903fe735e1',
    options: { dtype: 'q8' },
  },
  {
    // ONNX export of Alibaba-NLP/gte-multilingual-reranker-base (Apache-2.0).
    name: 'gte-multilingual-reranker-base (int8, ~341 MB)',
    id: 'onnx-community/gte-multilingual-reranker-base',
    revision: 'ee64367e35a2db0da46bb6497e13a18f8bd585cb',
    // transformers.js 4.3.2 has no 'new' architecture, so run the ONNX file directly.
    raw: 'onnx/model_quantized.onnx',
  },
  {
    name: 'bge-reranker-v2-m3 (int8, ~571 MB)',
    id: 'onnx-community/bge-reranker-v2-m3-ONNX',
    revision: '6f5ff65298512715a1e669753bc754d2bc8f367b',
    options: { dtype: 'q8' },
  },
]

// Same eligibility rule as the Rust example: on a date, a document's eligible revision is
// the highest one whose effective_from is not after that date, unless it is a deletion.
function eligible(workspace, date) {
  const current = new Map()
  for (const e of fixture.history) {
    if (e.workspace === workspace && (e.effective_from ?? '') <= date) current.set(e.id, e)
  }
  return [...current.values()].filter(e => !e.deleted)
}
const vectorOf = p => vectors.passages[`${p.workspace}/${p.id}/${p.revision}`]
const dot = (a, b) => a.reduce((sum, x, i) => sum + x * b[i], 0)

const cases = fixture.queries.map((q, i) => {
  const as_of = q.as_of ?? fixture.as_of
  const candidates = eligible(q.workspace, as_of)
    .map(p => ({ id: p.id, revision: p.revision, text: p.text, cosine: dot(vectors.queries[i], vectorOf(p)) }))
    .sort((a, b) => b.cosine - a.cosine || (a.id < b.id ? -1 : 1))
    .slice(0, K)
  return { ...q, as_of, candidates }
})

// Download a pinned ONNX file into node_modules (ignored by Git) and open a session.
async function rawModel(model) {
  const dir = new URL(`node_modules/.cache/raw-onnx/${model.id}/${model.revision}/`, import.meta.url)
  const file = new URL(model.raw, dir)
  if (!existsSync(file)) {
    mkdirSync(new URL('./', file), { recursive: true })
    const res = await fetch(`https://huggingface.co/${model.id}/resolve/${model.revision}/${model.raw}`)
    if (!res.ok) throw Error(`download failed: ${res.status}`)
    writeFileSync(file, Buffer.from(await res.arrayBuffer()))
  }
  const session = await ort.InferenceSession.create(fileURLToPath(file))
  return async inputs => {
    const feeds = {}
    for (const name of session.inputNames) {
      // XLM-R style tokenizers omit token_type_ids; the model expects a single segment.
      const source = inputs[name] ?? { data: new BigInt64Array(inputs.input_ids.data.length), dims: inputs.input_ids.dims }
      feeds[name] = new ort.Tensor('int64', source.data, source.dims)
    }
    const out = await session.run(feeds)
    return { logits: out[session.outputNames[0]] }
  }
}

const sigmoid = x => 1 / (1 + Math.exp(-x))
for (const model of RERANKERS) {
  const tokenizer = await AutoTokenizer.from_pretrained(model.id, { revision: model.revision })
  const net = model.raw
    ? await rawModel(model)
    : await AutoModelForSequenceClassification.from_pretrained(model.id, {
        revision: model.revision,
        ...model.options,
      })
  // Time inference only: tokenization plus one batched forward pass per query.
  const started = performance.now()
  for (const c of cases) {
    const inputs = tokenizer(c.candidates.map(() => c.query), {
      text_pair: c.candidates.map(p => p.text),
      padding: true,
      truncation: true,
    })
    const { logits } = await net(inputs)
    const scores = Array.from(logits.data, sigmoid)
    c[model.id] = c.candidates
      .map((p, j) => ({ id: p.id, score: scores[j] }))
      .sort((a, b) => b.score - a.score || (a.id < b.id ? -1 : 1))
  }
  model.ms_per_query = (performance.now() - started) / cases.length
}

// A gate returns the cited passage ID, or null for "no current source".
// Each signal is a function of the case; higher means more confident.
const signals = {
  'cosine top-1': c => ({ id: c.candidates[0].id, value: c.candidates[0].cosine }),
  'cosine margin (top-1 minus top-2)': c => ({
    id: c.candidates[0].id,
    value: c.candidates[0].cosine - c.candidates[1].cosine,
  }),
}
for (const model of RERANKERS) {
  signals[`${model.name}: score`] = c => ({ id: c[model.id][0].id, value: c[model.id][0].score })
  signals[`${model.name}: margin`] = c => ({
    id: c[model.id][0].id,
    value: c[model.id][0].score - c[model.id][1].score,
  })
}

function outcome(cases, signal, threshold) {
  const r = { correct: 0, wrong_citation: 0, false_abstention: 0, false_support: 0, correct_abstention: 0 }
  for (const c of cases) {
    const { id, value } = signal(c)
    const supported = value >= threshold
    if (c.expected === null) supported ? r.false_support++ : r.correct_abstention++
    else if (!supported) r.false_abstention++
    else id === c.expected ? r.correct++ : r.wrong_citation++
  }
  return r
}

const calibration = cases.filter(c => c.split === 'calibration')
const test = cases.filter(c => c.split === 'test')
const results = []
for (const [name, signal] of Object.entries(signals)) {
  const values = [...new Set(calibration.map(c => signal(c).value))].sort((a, b) => a - b)
  // Strict: the lowest threshold with zero false support and zero wrong citations on
  // calibration. Balanced: the threshold with the most correct decisions on calibration.
  let strict = Infinity
  let balanced = { score: -1, threshold: Infinity }
  for (const t of [...values, Infinity]) {
    const r = outcome(calibration, signal, t)
    if (r.false_support === 0 && r.wrong_citation === 0 && t < strict) strict = t
    const score = r.correct + r.correct_abstention
    if (score > balanced.score) balanced = { score, threshold: t }
  }
  for (const [rule, threshold] of [['strict', strict], ['balanced', balanced.threshold]]) {
    results.push({ signal: name, rule, threshold, test: outcome(test, signal, threshold) })
  }
}

const top1 = id => cases.filter(c => c.expected !== null && c[id][0].id === c.expected).length
const report = {
  date: '2026-12-15',
  synthetic: true,
  embedding: { id: vectors.model, revision: vectors.revision, dtype: vectors.dtype },
  rerankers: RERANKERS.map(m => ({ ...m, top1_answerable: top1(m.id) })),
  cosine_top1_answerable: cases.filter(c => c.expected !== null && c.candidates[0].id === c.expected).length,
  answerable: cases.filter(c => c.expected !== null).length,
  splits: {
    calibration: { answerable: calibration.filter(c => c.expected).length, unanswerable: calibration.filter(c => !c.expected).length },
    test: { answerable: test.filter(c => c.expected).length, unanswerable: test.filter(c => !c.expected).length },
  },
  results,
  cases: cases.map(({ candidates, ...c }) => ({
    ...c,
    candidates: candidates.map(({ id, cosine }) => ({ id, cosine })),
  })),
}
writeFileSync(new URL('research/answerability.json', root), JSON.stringify(report, null, 2) + '\n')

// Recorded reranker scores and gate decisions, so tests can replay the gate without models.
// Gates use the strict calibration thresholds from decision 021.
const GATES = [
  { model: 'Horizon-Labs/multilingual-reranker-small', kind: 'score', signal: 'multilingual-reranker-small mmBERT (int8, ~268 MB): score' },
  { model: 'onnx-community/bge-reranker-v2-m3-ONNX', kind: 'margin', signal: 'bge-reranker-v2-m3 (int8, ~571 MB): margin' },
].map(g => ({ ...g, threshold: results.find(r => r.signal === g.signal && r.rule === 'strict').threshold }))
const decide = (c, gate) => {
  const ranked = c[gate.model]
  const value = gate.kind === 'score' ? ranked[0].score : ranked[0].score - ranked[1].score
  if (!(value >= gate.threshold)) return { status: 'insufficient_evidence' }
  const top = c.candidates.find(p => p.id === ranked[0].id)
  return { status: 'supported', id: top.id, revision: top.revision }
}
const replay = {
  description: 'Recorded inputs for replaying the answerability gate without models (decision 021). Candidates are the top five eligible passages by exact cosine for each query in fixtures/semantic.json, in that order. scores[model][i] is the sigmoid reranker score of (query, candidate i). expected[model] is the gate decision. Regenerate with node tools/semantic/answerability.mjs.',
  embedding: report.embedding,
  gates: GATES.map(({ signal, ...g }) => ({ ...g, revision: RERANKERS.find(m => m.id === g.model).revision })),
  cases: cases.map((c, index) => ({
    index,
    workspace: c.workspace,
    as_of: c.as_of,
    split: c.split,
    expected_answer: c.expected,
    candidates: c.candidates.map(({ id, revision, cosine }) => ({ id, revision, cosine: Number(cosine.toFixed(6)) })),
    scores: Object.fromEntries(GATES.map(g => [g.model, c.candidates.map(p => Number(c[g.model].find(r => r.id === p.id).score.toFixed(6)))])),
    expected: Object.fromEntries(GATES.map(g => [g.model, decide(c, g)])),
  })),
}
writeFileSync(new URL('fixtures/semantic-scores.json', root), JSON.stringify(replay, null, 1) + '\n')
console.log(JSON.stringify({ ...report, cases: undefined }, null, 2))
