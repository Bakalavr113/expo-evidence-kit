import {
  openEvidenceKit,
  type Citation,
  type EvidenceIndex,
  type StoredRow,
} from 'expo-evidence-kit';

type Revision = Pick<Citation, 'id' | 'revision'>;
export type Library = EvidenceIndex & { removed: Map<string, Revision> };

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

function original(workspace: string, id: string, revision: number) {
  const [code, anchor, body] = sources.find(([key]) => key === id)!;
  return {
    id,
    code: code.startsWith('INV-') ? code : '',
    revision,
    anchor,
    text: workspace === 'Restaurant' ? body.replace('30 days', '90 days') : body,
  };
}

// Read the four demo IDs once to seed missing documents and retain tombstones.
export async function openLibrary(workspace: string): Promise<Library> {
  const db = await openEvidenceKit({ workspace });
  const removed = new Map<string, Revision>();
  try {
    for (const id of ids) {
      const row = await db.read(id);
      if (!row) await db.upsert(original(workspace, id, 1));
      else if (!row.section) removed.set(id, { id, revision: row.revision });
    }
    return { ...db, removed };
  } catch (error) {
    await db.close();
    throw error;
  }
}

function display(workspace: string, row: StoredRow | null): Citation[] {
  if (!row?.section) return [];
  const {
    id,
    revision,
    section: { text, anchor, code },
  } = row;
  return [
    {
      workspace,
      id,
      revision,
      anchor,
      code,
      quote: text,
      start: 0,
      end: new TextEncoder().encode(text).length,
    },
  ];
}

export async function librarySearch(
  db: Library,
  workspace: string,
  input: string,
  signal: AbortSignal
) {
  const query = input.trim();
  const demoId = ids.find((id) => id.toLowerCase() === query.toLowerCase());
  let hits: Citation[];
  if (!query) {
    const rows = await Promise.all(ids.map((id) => db.read(id)));
    hits = rows.flatMap((row) => display(workspace, row));
  } else if (/INV-/i.test(query)) {
    hits = (await db.lookupInvoice({ query: query.replace(/inv-/gi, 'INV-'), signal })).hits;
  } else if (demoId) {
    hits = display(workspace, await db.read(demoId));
  } else {
    hits = (await db.search({ query, signal })).hits;
  }
  return { hits, removed: [...db.removed.values()] };
}

export async function change(
  db: Library,
  workspace: string,
  item: Revision,
  text: string | null | undefined
) {
  const current = await db.read(item.id);
  if (!current || current.revision !== item.revision)
    throw Error('Source changed. Reopen this workspace.');
  const revision = current.revision + 1;
  const id = item.id;
  if (text === undefined) {
    if (current.section) throw Error('Source is active');
    await db.upsert(original(workspace, id, revision));
    db.removed.delete(id);
  } else if (!current.section) throw Error('Source deleted');
  else if (text === null) {
    await db.remove({ id, revision });
    db.removed.set(id, { id, revision });
  } else {
    if (!text.trim() || new TextEncoder().encode(text.trim()).length > 16384)
      throw Error('Enter a nonempty section up to 16 KB.');
    await db.upsert({ ...current.section, id, revision, text: text.trim() });
  }
}
