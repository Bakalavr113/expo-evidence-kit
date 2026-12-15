import { sqliteAdapter } from '../../packages/expo-evidence-kit/example/sqliteAdapter.ts'
import assert from 'node:assert/strict'
import { test, describe } from 'node:test'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { reference } from './reference.mts'
import { runCases } from './runner.mts'
import type { Open } from './contract.mts'

import { desktopSQLite } from './sqlite.mts'
import { DatabaseSync } from 'node:sqlite'

const probe = new DatabaseSync(':memory:')
const fts = probe.prepare("SELECT 1 WHERE sqlite_compileoption_used('ENABLE_FTS5')").get()
probe.close()
if (!fts && process.env.REQUIRE_FTS5) throw Error('Run with Node 26.8.2 for SQLite FTS5')
const skip = fts ? false : 'SQLite lacks FTS5. Run with Node 26.8.2.'

for (const backend of [reference, desktopSQLite])
  describe(backend.name, { skip: backend === reference ? false : skip }, () => {
    async function isolated(check: (open: Open) => Promise<void>) {
      const directory = mkdtempSync(join(tmpdir(), 'evidence-'))
      try {
        await check(backend(directory))
      } finally {
        rmSync(directory, { recursive: true, force: true })
      }
    }

    test('all synthetic invoice steps including account changes and reopen', () =>
      isolated(async (open) => {
        assert.deepEqual(await runCases(open), { steps: 13, checks: 7 })
      }))

    test('exact codes, retries, conflicts and durable tombstones', () =>
      isolated(async (open) => {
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
        } finally {
          await first.close()
        }
        const next = await open('hotel')
        try {
          await assert.rejects(next.upsert(doc), /stale/)
          await assert.rejects(next.upsert({ ...doc, revision: 2 }), /conflict/)
          assert.equal((await next.search(doc.code)).status, 'insufficient_evidence')
        } finally {
          await next.close()
        }
      }))

    test('runner rejects a foreign workspace even when the quote is correct', () =>
      isolated(async (open) => {
        await assert.rejects(
          runCases(async (name) => {
            const adapter = await open(name)
            return {
              ...adapter,
              async search(query) {
                return { ...(await adapter.search(query)), workspace: 'wrong' }
              },
            }
          }),
          /step 4 hotel search/,
        )
      }))

    test('ambiguous sources abstain until one is removed', () =>
      isolated(async (open) => {
        const db = await open('hotel')
        try {
          const doc = { id: 'a', revision: 1, code: 'INV-22', quote: '30 days' }
          await db.upsert(doc)
          await db.upsert({ ...doc, id: 'b', quote: '90 days' })
          assert.deepEqual(await db.ask('INV-22'), { workspace: 'hotel', status: 'insufficient_evidence' })
          await db.remove({ id: 'a', revision: 2 })
          assert.deepEqual(await db.ask('INV-22'), {
            workspace: 'hotel',
            status: 'supported',
            id: 'b',
            revision: 1,
            quote: '90 days',
          })
        } finally {
          await db.close()
        }
      }))

    test('invalid workspace identifiers cannot alias another account', () =>
      isolated(async (open) => {
        for (const name of ['', ' ', '\uD800', '\uDC00']) await assert.rejects(open(name), /workspace/)
      }))

    test('reject invalid writes without changing live data', () =>
      isolated(async (open) => {
        const db = await open('hotel')
        try {
          const doc = { id: 'a', revision: 1, code: 'INV-7', quote: '30 days' }
          await db.upsert(doc)
          for (const patch of [
            { id: ' ' },
            { quote: ' ' },
            { code: 'INV-7 ' },
            { quote: 'abc\0xyz' },
            { revision: 2 ** 53 },
            { revision: -1 },
            { revision: 1.5 },
          ]) {
            await assert.rejects(db.upsert({ ...doc, revision: 2, ...patch }))
          }
          assert.equal((await db.search('INV-7')).status, 'supported')
          for (const query of ['INV-7\u0301', 'INV-7_1', 'INV-7B']) {
            assert.equal((await db.ask(query)).status, 'insufficient_evidence')
          }
        } finally {
          await db.close()
        }
      }))
  })

test('FTS replacement, rollback, literal syntax, tombstones and account changes', { skip }, async () => {
  const directory = mkdtempSync(join(tmpdir(), 'e05-'))
  const open = desktopSQLite(directory)
  const doc = { id: 'a', code: 'INV-1', revision: 2, quote: 'Київ alpha' }
  try {
    const db = await open('../Hotel')
    await db.batch([{ ...doc, id: 'b' }, doc])
    await db.batch([doc, { ...doc, id: 'c' }])
    assert.deepEqual(
      (await db.keywords('Київ', 2)).map((r) => r.id),
      ['a', 'b'],
    )
    assert.equal((await db.keywords('alpha" OR "missing')).length, 0)
    await assert.rejects(db.keywords('alpha', 0))
    await assert.rejects(db.batch(Array(101).fill(doc)))
    await assert.rejects(
      db.batch([
        { ...doc, id: 'z', quote: 'oops' },
        { ...doc, revision: 1 },
      ]),
      /stale/,
    )
    assert.equal((await db.keywords('oops')).length, 0)
    await db.upsert({ ...doc, revision: 3, code: 'INV-2', quote: 'beta' })
    assert.deepEqual(
      (await db.keywords('alpha')).map((r) => r.id),
      ['b', 'c'],
    )
    assert.equal((await db.keywords('beta')).length, 1)
    await db.remove({ id: 'a', revision: 4 })
    const pending = db.keywords('alpha')
    const other = open('../hotel')
    await assert.rejects(pending, /closed/)
    const next = await other
    await db.close()
    assert.equal((await next.keywords('alpha')).length, 0)
    await next.close()
    const again = await open('../Hotel')
    assert.equal((await again.keywords('beta')).length, 0)
    await again.upsert({ ...doc, revision: 5, quote: 'restored' })
    assert.equal((await again.keywords('restored')).length, 1)
    await again.close()
  } finally {
    rmSync(directory, { recursive: true, force: true })
  }
})

test('bound outstanding reads and large batches, then recover capacity', { skip }, async () => {
  const directory = mkdtempSync(join(tmpdir(), 'e05-'))
  const db = await desktopSQLite(directory)('limits')
  try {
    const reads = Array.from({ length: 32 }, () => db.search('INV-1'))
    await assert.rejects(db.search('INV-1'), /busy/)
    await Promise.all(reads)
    const docs = Array.from({ length: 100 }, (_, i) => ({
      id: String(i),
      revision: 1,
      quote: 'x '.repeat(8192),
      code: 'INV-' + i,
    }))
    const pending = db.batch(docs)
    await assert.rejects(db.batch(docs), /busy/)
    await pending
    await db.batch(docs)
    assert.equal((await db.search('INV-1')).status, 'supported')
  } finally {
    await db.close()
    rmSync(directory, { recursive: true, force: true })
  }
})

test('switch during an in-flight query discards its reply and closes the old connection once', async () => {
  let started!: () => void
  let release!: () => void
  const reading = new Promise<void>((resolve) => {
    started = resolve
  })
  const wait = new Promise<void>((resolve) => {
    release = resolve
  })
  let closed = 0
  const open = sqliteAdapter(async () => ({
    async execAsync() {},
    async runAsync() {},
    async getAllAsync<T>() {
      started()
      await wait
      return [{ id: 'old', revision: 1, quote: 'old' }] as T[]
    },
    async closeAsync() {
      closed++
    },
  }))
  const first = await open('hotel')
  const result = first.search('INV-1')
  await reading
  const next = open('restaurant')
  release()
  await assert.rejects(result, /closed/)
  const second = await next
  await first.close()
  assert.equal(closed, 1)
  await second.close()
  assert.equal(closed, 2)
})

test('SQLite comparison takes an alphanumeric pattern per workspace', { skip }, async () => {
  const directory = mkdtempSync(join(tmpdir(), 'e05-orders-'))
  const db = await desktopSQLite(directory)('orders', { prefix: 'PO-', body: 'alphanumeric' })
  try {
    const row = { id: 'a', revision: 1, code: 'PO-A7', quote: 'Tuesday' }
    await db.upsert(row)
    assert.equal((await db.search('Where is PO-A7?')).status, 'supported')
    for (const code of ['INV-1', 'PO-Ａ7', 'PO-A７', 'PO-', 'РО-A7']) {
      assert.equal((await db.ask(code)).status, 'insufficient_evidence')
      await assert.rejects(db.upsert({ ...row, code, revision: 2 }))
    }
  } finally {
    await db.close()
    rmSync(directory, { recursive: true, force: true })
  }
})
