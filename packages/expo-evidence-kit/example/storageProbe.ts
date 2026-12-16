import { openDatabaseAsync } from 'expo-sqlite';
import { openEvidenceKit } from 'expo-evidence-kit';
import { residentMB } from 'expo-evidence-kit/diagnostics';
import cases from '../../../fixtures/cases.json';
import { sqliteAdapter, type SQLiteIndex } from './sqliteAdapter';

const sqlite = sqliteAdapter((file) => openDatabaseAsync(file, { useNewConnection: true }));

// QA builds only. Use a fresh disposable emulator for each run.
async function nativeFixture() {
  let index: Awaited<ReturnType<typeof openEvidenceKit>> | undefined;
  let workspace = '';
  let checks = 0;
  try {
    for (const step of cases.steps) {
      if (!index || workspace !== step.workspace || step.op === 'reopen') {
        await index?.close();
        workspace = step.workspace;
        index = await openEvidenceKit({ workspace });
      }
      if (step.op === 'reopen') continue;
      if (step.op === 'upsert')
        await index.upsert({
          id: step.id!,
          revision: step.revision!,
          text: step.quote!,
          code: step.code!,
        });
      else if (step.op === 'remove') await index.remove({ id: step.id!, revision: step.revision! });
      else {
        const result = await index.lookupCode({ query: step.query! });
        const hit = result.hits[0];
        const actual =
          result.status === 'supported' ? [hit.id, hit.revision, hit.quote] : result.status;
        if (
          (hit && hit.workspace !== workspace) ||
          JSON.stringify(actual) !== JSON.stringify(step.expected)
        )
          throw Error('Native fixture failed at ' + checks);
        checks++;
      }
    }
    if (checks !== 7) throw Error('Missing native checks');
  } finally {
    await index?.close();
  }
}

async function fixture() {
  let index: SQLiteIndex | undefined;
  let workspace = '';
  let checks = 0;
  try {
    for (const step of cases.steps) {
      if (!index || workspace !== step.workspace || step.op === 'reopen') {
        await index?.close();
        workspace = step.workspace;
        index = await sqlite(workspace);
      }
      switch (step.op) {
        case 'reopen':
          break;
        case 'upsert':
          await index.upsert({
            id: step.id!,
            revision: step.revision!,
            code: step.code!,
            quote: step.quote!,
          });
          break;
        case 'remove':
          await index.remove({ id: step.id!, revision: step.revision! });
          break;
        case 'ask':
        case 'search': {
          const result = await index[step.op](step.query!);
          const actual =
            result.status === 'supported'
              ? [result.id, result.revision, result.quote]
              : result.status;
          if (
            result.workspace !== workspace ||
            JSON.stringify(actual) !== JSON.stringify(step.expected)
          )
            throw Error('Fixture mismatch at check ' + (checks + 1));
          checks++;
          break;
        }
        default:
          throw Error('Unknown fixture operation');
      }
    }
    if (checks !== 7 || (await index!.keywords('Payment')).length !== 1)
      throw Error('Fixture failed');
    await index!.upsert({ id: 'terms', revision: 2, code: 'INV-418', quote: 'Updated' });
    if ((await index!.keywords('Payment')).length) throw Error('Stale FTS');
    await index!.remove({ id: 'terms', revision: 3 });
    if ((await index!.keywords('Updated')).length) throw Error('Deleted FTS');
  } finally {
    await index?.close();
  }
}

function row(i: number) {
  return {
    id: 'doc-' + i,
    revision: 1,
    code: 'INV-' + i,
    quote: 'Payment due in 14 days for contract' + i,
  };
}

async function timed(query: (i: number) => Promise<void>) {
  const start = performance.now();
  for (let i = 0; i < 20; i++) await query(i);
  return +((performance.now() - start) / 20).toFixed(3);
}

export async function storageProbe(signal: AbortSignal, report: (text: string) => void) {
  const samples: string[] = [];
  const sample = async (stage: string, data: object = {}) => {
    const message = JSON.stringify({ stage, ...data, rssMB: +(await residentMB()).toFixed(2) });
    samples.push(message);
    console.info('E05', message);
    report(message);
  };
  const check = () => {
    if (signal.aborted) throw Error('Stopped');
  };
  // Optional QA mode. Relaunch the app at each checkpoint to time a fresh process.
  const cold = process.env.EXPO_PUBLIC_E05_COLD === '1';
  const checkpoint = async (count?: number, writeMs = 0) => {
    const db = await openDatabaseAsync('e05-report.db', { useNewConnection: true });
    try {
      await db.execAsync('CREATE TABLE IF NOT EXISTS report (samples TEXT NOT NULL)');
      if (count !== undefined) {
        await db.runAsync('INSERT INTO report VALUES (?)', [
          JSON.stringify({ count, writeMs, samples }),
        ]);
        return;
      }
      const last = await db.getFirstAsync<{ samples: string }>(
        'SELECT samples FROM report ORDER BY rowid DESC LIMIT 1'
      );
      if (last)
        return JSON.parse(last.samples) as { count: number; writeMs: number; samples: string[] };
    } finally {
      await db.closeAsync();
    }
  };
  const saved = cold ? await checkpoint() : undefined;
  if (saved) samples.push(...saved.samples);
  else {
    await fixture();
    await nativeFixture();
    await sample('fixture', { nativeChecks: 7 });
  }
  for (const kind of ['sqlite', 'rust'] as const) {
    if (saved && kind === 'sqlite') continue;
    const workspace = '__storage_probe';
    const open = async () => {
      if (kind === 'sqlite') {
        const db = await sqlite(workspace);
        return {
          load: (i: number) => db.batch(Array.from({ length: 100 }, (_, j) => row(i + j))),
          exact: async (i: number) => (await db.search(row(i).code)).status === 'supported',
          words: async (i: number) => (await db.keywords('contract' + i))[0]?.id,
          bytes: db.bytes,
          close: db.close,
        };
      }
      const db = await openEvidenceKit({ workspace });
      return {
        load: (i: number) =>
          db.apply(
            Array.from({ length: 100 }, (_, j) => {
              const { quote, ...doc } = row(i + j);
              return { ...doc, type: 'upsert' as const, text: quote };
            })
          ),
        exact: async (i: number) =>
          (await db.lookupCode({ query: row(i).code })).hits[0]?.id === row(i).id,
        words: async (i: number) => (await db.search({ query: 'contract' + i })).hits[0]?.id,
        bytes: async () => undefined,
        close: db.close,
      };
    };
    const opening = performance.now();
    let db = await open();
    const coldOpenMs = +(performance.now() - opening).toFixed(2);
    let count = saved?.count ?? 0;
    let writeMs = saved?.writeMs ?? 0;
    try {
      if (saved) {
        if (!(await db.exact(count - 1)) || (await db.words(count - 1)) !== row(count - 1).id)
          throw Error('Missing checkpoint');
        await sample('rust-cold', { count, coldOpenMs });
      } else if (await db.exact(0)) throw Error('Use a clean QA install');
      while (count < 100000) {
        check();
        const start = performance.now();
        await db.load(count);
        writeMs += performance.now() - start;
        count += 100;
        if (count % 5000 === 0) await sample(kind + '-load', { count });
        if (![1000, 10000, 100000].includes(count)) continue;
        const bytes = await db.bytes();
        await db.close();
        const before = performance.now();
        db = await open();
        const reopenMs = +(performance.now() - before).toFixed(2);
        const exactMs = await timed(async (i) => {
          if (!(await db.exact(count - i - 1))) throw Error('Missing invoice');
        });
        const keywordMs = await timed(async (i) => {
          const n = count - i - 1;
          if ((await db.words(n)) !== row(n).id) throw Error('Missing keyword');
        });
        await sample(kind, {
          count,
          writeMs: Math.round(writeMs),
          reopenMs,
          exactMs,
          keywordMs,
          bytes,
        });
        if (cold && kind === 'rust') {
          await db.close();
          await checkpoint(count, writeMs);
          await sample('relaunch', { count });
          return;
        }
      }
    } finally {
      await db.close();
    }
    await sample(kind + '-closed');
  }
  await sample('done');
  // iOS Release can suppress console output. Save only synthetic metrics after timing.
  const metrics = await openDatabaseAsync('e05-report.db', { useNewConnection: true });
  try {
    await metrics.execAsync('CREATE TABLE IF NOT EXISTS report (samples TEXT NOT NULL)');
    await metrics.runAsync('INSERT INTO report VALUES (?)', [samples.join('\n')]);
  } finally {
    await metrics.closeAsync();
  }
  report('Complete · metrics saved in e05-report.db');
}
