import { EvidenceError, openEvidenceKit } from 'expo-evidence-kit';

import { librarySearch, openLibrary } from './library';

function expect(ok: unknown, label: string) {
  if (!ok) throw Error('Failed: ' + label);
}
async function refused(job: Promise<unknown>, code: string, index?: number) {
  try {
    await job;
  } catch (error) {
    expect(error instanceof EvidenceError, code);
    const { code: actual, index: position } = error as EvidenceError;
    return expect(actual === code && position === index, code + ' but got ' + actual);
  }
  throw Error('Not refused: ' + code);
}

// Schedules, erasure and refusal reasons through the real native bridge.
async function rules() {
  const db = await openEvidenceKit({ workspace: '__rules' });
  try {
    const terms = { id: 'terms', code: 'INV-1' };
    const scheduled = { ...terms, revision: 2, text: '14 days', effectiveFrom: '2027-01-01' };
    await db.upsert({ ...terms, revision: 1, text: '30 days' });
    await db.upsert(scheduled);
    await refused(
      db.apply([
        { type: 'remove', id: 'other', revision: 1 },
        { type: 'upsert', ...terms, revision: 3, text: 'typo fixed' },
      ]),
      'SCHEDULED_CONFLICT',
      1
    );
    const ask = (query: string, asOf?: string) => db.lookupCode({ query, asOf });
    expect((await ask('INV-1', '2027-01-01')).hits[0]?.quote === '14 days', 'scheduled rule');
    expect((await db.read('terms', '2026-12-31'))?.revision === 1, 'dated read');
    await db.upsert({ id: 'a', revision: 1, text: "об'єкт", code: 'INV-2' });
    await db.upsert({ id: 'b', revision: 1, text: 'credit note', code: 'INV-2' });
    const twins = await ask('INV-2');
    expect(
      twins.status === 'insufficient_evidence' && twins.ambiguousDocuments === 2,
      'ambiguous code'
    );
    expect((await db.search({ query: 'обʼєкт' })).hits[0]?.id === 'a', 'apostrophe');
    expect((await db.compact('2027-01-01')) === 1, 'compact');
    await refused(db.search({ query: 'days', asOf: '2026-12-31' }), 'HISTORY_COMPACTED');
    await db.upsert({ ...terms, revision: 3, text: '10 days' }, { supersedeScheduled: true });
    await db.remove({ id: 'terms', revision: 4 });
    const gone = await ask('INV-1');
    expect(gone.status === 'insufficient_evidence' && gone.excludedDeleted === 1, 'deleted count');
    expect((await db.deleteV1Archive()) === false, 'archive');
  } finally {
    await db.close();
  }
}

// Release QA on a fresh synthetic install. Exercise the same path as the Library screen.
export async function codeProbe() {
  const workspace = 'Purchasing';
  const signal = new AbortController().signal;
  for (let pass = 0; pass < 2; pass++) {
    const db = await openLibrary(workspace);
    try {
      const search = (input: string) => librarySearch(db, workspace, input, signal);
      for (const code of ['PO-A7', 'PO-127']) {
        const { hits } = await search('Where is ' + code + '?');
        const hit = hits[0];
        if (
          hits.length !== 1 ||
          hit.workspace !== workspace ||
          hit.id !== code ||
          hit.code !== code ||
          !hit.quote ||
          hit.end !== new TextEncoder().encode(hit.quote).length
        )
          throw Error('Wrong citation for ' + code);
      }
      for (const input of ['PO-A7 PO-127', 'PO-Ａ7', 'PO-a7', 'PO-A7\u0301']) {
        if ((await search(input)).hits.length) throw Error('Unexpected match for ' + input);
      }
    } finally {
      await db.close();
    }
  }
  await rules();
  const message = 'Codes, schedules, erasure and refusal reasons passed';
  console.info('Evidence probe', message);
  return message;
}
