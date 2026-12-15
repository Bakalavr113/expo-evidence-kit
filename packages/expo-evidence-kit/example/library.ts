import { openDatabaseAsync } from 'expo-sqlite';
import { openEvidenceKit, rankEvidence, type Citation } from 'expo-evidence-kit';
import { sqliteAdapter, type SQLiteIndex, type LibraryRow } from './sqliteAdapter';

const open = sqliteAdapter((file) => openDatabaseAsync(file, { useNewConnection: true }), true);
export const sources = [
  [
    'INV-418',
    'Payment terms',
    'Invoices are due within 30 days of receipt. Include the invoice number with your payment.',
  ],
  [
    'PO-127',
    'Receiving hours',
    'Deliveries are accepted Monday through Friday, 08:00 to 16:00 at the west entrance.',
  ],
  [
    'INV-4180',
    'Freight agreement',
    'Freight payment is due in 45 days. Attach the signed delivery receipt.',
  ],
  ['OPS-09', 'Team notes', 'Київ · Приймання товарів до 16:00. Контактна особа — менеджер зміни.'],
];
const ids = sources.map(([code]) => code);

export function original(workspace: string, id: string, revision: number): LibraryRow {
  const [code, anchor, body] = sources.find(([key]) => key === id)!;
  return {
    id,
    code,
    revision,
    anchor,
    quote: workspace === 'Restaurant' ? body.replace('30 days', '90 days') : body,
  };
}

// One-time import of the four demo IDs only. Never overwrite an existing tombstone.
export async function openLibrary(workspace: string) {
  const db = await open(workspace);
  try {
    const rows = await db.rows(ids);
    if (rows.length !== ids.length) {
      const legacy = await openEvidenceKit({ workspace });
      try {
        const seed: LibraryRow[] = [];
        for (const id of ids) {
          const row = await legacy.read(id);
          if (!row) seed.push(original(workspace, id, 1));
          else
            seed.push({
              id,
              revision: row.revision,
              anchor: row.section?.anchor ?? null,
              quote: row.section?.text ?? null,
              code: row.section?.code ?? null,
            });
        }
        await db.seed(seed);
      } finally {
        await legacy.close();
      }
    }
    return db;
  } catch (error) {
    await db.close();
    throw error;
  }
}

export async function librarySearch(
  db: SQLiteIndex,
  workspace: string,
  input: string,
  signal: AbortSignal
) {
  const query = input.trim();
  const invoice = /INV-/i.test(query);
  let matches: { id: string; revision: number }[];
  if (!query) matches = [];
  else if (invoice) {
    const result = await db.search(query.replace(/inv-/gi, 'INV-'));
    matches = result.status === 'supported' ? [result] : [];
  } else if (ids.includes(query.toUpperCase())) {
    matches = await db.rows([query.toUpperCase()]);
  } else matches = await db.keywords(query);
  const rows = await db.rows(ids);
  const removed = rows.filter((row) => row.quote === null);
  const active = rows.flatMap(({ id, revision, code, quote, anchor }) =>
    quote && anchor && code ? [{ id, revision, section: { code, anchor, text: quote } }] : []
  );
  if (!query) matches = ids.flatMap((id) => active.filter((r) => r.id === id));
  const keyword = matches.map(({ id, revision }, i) => ({
    id,
    revision,
    workspace,
    score: matches.length - i,
  }));
  const { hits } = await rankEvidence({ workspace, active, keyword, signal });
  return { hits, removed };
}

export async function change(
  db: SQLiteIndex,
  workspace: string,
  item: Pick<Citation, 'id' | 'revision'>,
  text: string | null | undefined
) {
  const [current] = await db.rows([item.id]);
  if (!current || current.revision !== item.revision)
    throw Error('Source changed. Reopen this workspace.');
  const revision = current.revision + 1;
  if (text === undefined) {
    if (current.quote !== null) throw Error('Source is active');
    await db.save(original(workspace, item.id, revision));
  } else if (current.quote === null) throw Error('Source deleted');
  else if (text === null)
    await db.save({ id: item.id, revision, code: null, anchor: null, quote: null });
  else {
    if (!text.trim() || new TextEncoder().encode(text.trim()).length > 16384)
      throw Error('Enter a nonempty section up to 16 KB.');
    await db.save({ ...current, revision, quote: text.trim() });
  }
}
