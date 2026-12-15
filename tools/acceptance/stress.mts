import { strict as assert } from 'node:assert'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { desktopSQLite } from './sqlite.mts'

const directory = mkdtempSync(join(tmpdir(), 'e05-'))
const open = desktopSQLite(directory)
const row = (i: number) => ({
  id: 'doc-' + i,
  revision: 1,
  code: 'INV-' + i,
  quote: 'Payment due in 14 days for contract' + i,
})
let db = await open('synthetic')
try {
  let writeMs = 0
  for (let count = 100; count <= 100000; count += 100) {
    const start = performance.now()
    await db.batch(Array.from({ length: 100 }, (_, i) => row(count - 100 + i)))
    writeMs += performance.now() - start
    if (![1000, 10000, 100000].includes(count)) continue
    await db.close()
    const before = performance.now()
    db = await open('synthetic')
    const reopenMs = performance.now() - before
    const exact = performance.now()
    for (let i = count - 20; i < count; i++) {
      const result = await db.search(row(i).code)
      assert(result.status === 'supported' && result.id === row(i).id)
    }
    const keyword = performance.now()
    for (let i = count - 20; i < count; i++) {
      assert.equal((await db.keywords('contract' + i))[0]?.id, row(i).id)
    }
    const end = performance.now()
    console.log(
      JSON.stringify({
        count,
        writeMs,
        reopenMs,
        exactMs: (keyword - exact) / 20,
        keywordMs: (end - keyword) / 20,
        bytes: await db.bytes(),
        rss: process.memoryUsage().rss,
      }),
    )
  }
  for (let pass = 0; pass < 10; pass++) {
    await db.close()
    db = await open('synthetic')
    assert.equal((await db.keywords('Payment')).length, 5)
  }
  for (let i = 0; i < 1000; i++) {
    const doc = row(i)
    await db.upsert({ ...doc, revision: 2, quote: 'updated' + i })
    await db.remove({ id: doc.id, revision: 3 })
  }
  await db.close()
  db = await open('synthetic')
  for (let i = 0; i < 1000; i++) {
    assert.equal((await db.search(row(i).code)).status, 'insufficient_evidence')
    assert.equal((await db.keywords('updated' + i)).length, 0)
    assert.equal((await db.keywords('contract' + i)).length, 0)
  }
  assert.equal((await db.search(row(1000).code)).status, 'supported')
  console.log('PASS 10 reopens, 1000 replacements and 1000 durable deletions')
} finally {
  await db.close()
  rmSync(directory, { recursive: true, force: true })
}
