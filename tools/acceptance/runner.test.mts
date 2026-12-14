import assert from 'node:assert/strict'
import { test } from 'node:test'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { reference } from './reference.mts'
import { runCases } from './runner.mts'
import type { Open } from './contract.mts'

async function isolated(check: (open: Open) => Promise<void>) {
  const directory = mkdtempSync(join(tmpdir(), 'evidence-'))
  try { await check(reference(directory)) }
  finally { rmSync(directory, { recursive: true, force: true }) }
}

test('all synthetic invoice steps including account changes and reopen', () => isolated(async open => {
  assert.deepEqual(await runCases(open), { steps: 13, checks: 7 })
}))

test('exact codes, retries, conflicts and durable tombstones', () => isolated(async open => {
  const doc = { id: 'terms', revision: 1, code: 'INV-0418', quote: '14 days' }
  const first = await open('hotel')
  try {
    await first.upsert(doc)
    await first.upsert(doc)
    await assert.rejects(first.upsert({ ...doc, quote: 'other' }), /conflict/)
    for (const query of ['INV-418', 'INV-04180', 'XINV-0418', 'INV-0418-A', 'INV-0418 INV-5', 'Why?']) {
      assert.equal((await first.ask(query)).status, 'insufficient_evidence')
    }
    assert.equal((await first.ask('INV-0418?')).status, 'supported')
    await first.remove({ id: doc.id, revision: 2 })
  } finally { await first.close() }
  const next = await open('hotel')
  try {
    await assert.rejects(next.upsert(doc), /stale/)
    await assert.rejects(next.upsert({ ...doc, revision: 2 }), /conflict/)
    assert.equal((await next.search(doc.code)).status, 'insufficient_evidence')
  } finally { await next.close() }
}))

test('runner rejects a foreign workspace even when the quote is correct', () => isolated(async open => {
  await assert.rejects(runCases(async name => {
    const adapter = await open(name)
    return { ...adapter, async search(query) {
      return { ...await adapter.search(query), workspace: 'wrong' }
    } }
  }), /step 4 hotel search/)
}))

test('ambiguous sources abstain until one is removed', () => isolated(async open => {
  const db = await open('hotel')
  try {
    const doc = { id: 'a', revision: 1, code: 'INV-22', quote: '30 days' }
    await db.upsert(doc)
    await db.upsert({ ...doc, id: 'b', quote: '90 days' })
    assert.deepEqual(await db.ask('INV-22'), { workspace:'hotel', status:'insufficient_evidence' })
    await db.remove({id:'a', revision:2})
    assert.deepEqual(await db.ask('INV-22'), {workspace:'hotel',status:'supported',id:'b',revision:1,quote:'90 days'})
  } finally { await db.close() }
}))

test('invalid workspace identifiers cannot alias another account', () => isolated(async open => {
  for (const name of ['', ' ', '\uD800', '\uDC00']) await assert.rejects(open(name), /workspace/)
}))

test('reject invalid writes without changing live data', () => isolated(async open => {
  const db = await open('hotel')
  try {
    const doc = { id: 'a', revision: 1, code: 'INV-7', quote: '30 days' }
    await db.upsert(doc)
    for (const patch of [{id:' '}, {quote:' '}, {code:'INV-7 '}, {quote:'abc\0xyz'}, {revision:2 ** 53}, {revision:-1},{revision:1.5}]) {
      await assert.rejects(db.upsert({...doc,revision:2,...patch}))
    }
    assert.equal((await db.search('INV-7')).status,'supported')
    for (const query of ['INV-7\u0301','INV-7_1','INV-7B']) {
      assert.equal((await db.ask(query)).status,'insufficient_evidence')
    }
  } finally { await db.close() }
}))
