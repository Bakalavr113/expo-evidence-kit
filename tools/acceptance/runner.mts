import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import type { Adapter, Open, Result } from './contract.mts'

function nonempty(value: unknown): string {
  assert(typeof value === 'string' && value.trim().length > 0)
  return value
}
function revision(value: unknown): number {
  assert(typeof value === 'number' && Number.isSafeInteger(value) && value >= 0)
  return value
}
function expected(workspace: string, value: unknown): Result {
  if (value === 'insufficient_evidence') return { workspace, status: value }
  assert(Array.isArray(value) && value.length === 3)
  return { workspace, status: 'supported', id: nonempty(value[0]),
    revision: revision(value[1]), quote: nonempty(value[2]) }
}

export async function runCases(open: Open) {
  const path = new URL('../../fixtures/cases.json', import.meta.url)
  const fixture = JSON.parse(readFileSync(path, 'utf8'))
  assert(fixture.synthetic === true && Array.isArray(fixture.steps))
  let current: Adapter | undefined
  let workspace: string | undefined
  let checks = 0
  try {
    for (const [index, step] of fixture.steps.entries()) {
      const name = nonempty(step.workspace)
      if (!current || name !== workspace || step.op === 'reopen') {
        await current?.close()
        current = undefined
        current = await open(name)
        workspace = name
      }
      switch (step.op) {
        case 'reopen': break
        case 'upsert':
          await current.upsert({ id: nonempty(step.id), revision: revision(step.revision),
            code: nonempty(step.code), quote: nonempty(step.quote) })
          break
        case 'remove':
          await current.remove({ id: nonempty(step.id), revision: revision(step.revision) })
          break
        case 'search':
        case 'ask': {
          const query = nonempty(step.query)
          const result = step.op === 'search' ? await current.search(query) : await current.ask(query)
          assert.deepEqual(result, expected(name, step.expected), `step ${index + 1} ${name} ${step.op}`)
          checks++
          break
        }
        default: throw Error(`unknown operation at step ${index + 1}`)
      }
    }
    return { steps: fixture.steps.length, checks }
  } finally {
    await current?.close()
  }
}
