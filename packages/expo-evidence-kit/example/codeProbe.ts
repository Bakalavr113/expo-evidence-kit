import { librarySearch, openLibrary } from './library';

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
  const message = 'PO-A7 and PO-127 passed before and after reopen';
  console.info('T4', message);
  return message;
}
