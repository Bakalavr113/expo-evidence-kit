// Minimal adapter surface for comparing implementations against cases.json.
export type Revision = { id: string; revision: number }
export type Invoice = Revision & { code: string; quote: string }
export type Result = { workspace: string } & (
  | ({ status: 'supported'; quote: string } & Revision)
  | { status: 'insufficient_evidence' }
)
export interface Adapter {
  upsert(document: Invoice): Promise<void>
  remove(key: Revision): Promise<void>
  search(query: string): Promise<Result>
  ask(query: string): Promise<Result>
  close(): Promise<void>
}
export type Open = (workspace: string) => Promise<Adapter>
