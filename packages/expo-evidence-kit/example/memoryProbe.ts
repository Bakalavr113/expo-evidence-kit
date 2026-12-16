import { openEvidenceKit } from 'expo-evidence-kit';
import { residentMB } from 'expo-evidence-kit/diagnostics';

// Explicit QA build only. Use a disposable simulator or emulator.
export async function memoryProbe(signal: AbortSignal, report: (text: string) => void) {
  const workspace = '__synthetic_memory_v1';
  const count = 10000;
  const sample = async (stage: string) => {
    const rss = await residentMB();
    console.info('Evidence memory', stage, rss);
    report(stage + ' · ' + rss.toFixed(1) + ' MB');
  };
  const check = () => {
    if (signal.aborted) throw Error('Stopped');
  };
  await sample('start');
  for (let pass = 0; pass < 3; pass++) {
    check();
    const index = await openEvidenceKit({ workspace, ukrainian: true });
    try {
      if (pass === 0) {
        for (let i = 0; i < count; i++) {
          check();
          await index.upsert({
            id: 'document-' + String(i).padStart(32, '0'),
            revision: 1,
            code: 'INV-' + i,
            anchor: 'terms',
            text: 'Payment is due in 14 days from receipt of this invoice please include the reference number and contact the supplier for delivery details',
          });
          if ((i + 1) % 1000 === 0) await sample('loaded-' + (i + 1));
        }
      }
      await sample('open-' + (pass + 1));
      for (let i = 0; i < 50; i++) {
        check();
        const result = await index.search({ query: 'payment' });
        if (result.hits.length !== 5) throw Error('Unexpected hit count');
      }
      await sample('searched-' + (pass + 1));
    } finally {
      await index.close();
    }
    await sample('closed-' + (pass + 1));
  }
  await sample('complete');
}
