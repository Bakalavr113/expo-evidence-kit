let score = try cosineSimilarity(left: [1, 0, 0], right: [0.8, 0.6, 0])
precondition(abs(score - 0.8) < 1e-6)
do {
    _ = try cosineSimilarity(left: [1], right: [1, 2])
    fatalError("Expected mismatched dimensions")
} catch SimilarityError.DimensionMismatch(let left, let right) {
    precondition(left == 1 && right == 2)
}
print("Swift passed: cosine = \(score), dimension mismatch = (1, 2)")

import Foundation
let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
defer { try? FileManager.default.removeItem(at: root) }
let orders = Pattern(prefix: "PO-", alphanumeric: true)
let db = try openWorkspace(root: root.path, name: "smoke",
                           config: Config(ukrainian: false, pattern: orders, embedding: nil, gate: nil))
func change(_ id: String, _ text: String) -> Change {
    let section = Section(text: text, anchor: "page", code: "PO-A1")
    return Change(row: StoredRow(id: id, revision: 1, section: section), effectiveFrom: nil)
}
try db.apply(changes: [change("a", "Due")], supersedeScheduled: false)
do {
    try db.apply(changes: [change("b", "Later"), change("a", "Changed")], supersedeScheduled: false)
    fatalError("Expected conflict")
} catch StoreError.Conflict(let index) { precondition(index == 1) }
let rolledBack = try db.read(id: "b", asOf: nil)
precondition(rolledBack == nil)
let query = Query(text: "PO-A1", code: nil, limit: 1, asOf: nil, exact: true)
guard case .supported(.exactCode, let hits) = try db.query(query: query), hits.first?.quote == "Due"
    else { fatalError("Missing citation") }
try db.shutdown()
print("Swift typed workspace passed")

let vectors = try openWorkspace(root: root.path, name: "smoke", config: Config(
  ukrainian: false, pattern: orders, embedding: Embedding(model: "fixture", dimension: 2),
  gate: Gate(reranker: "fixture", margin: false, threshold: 0.5)))
var chunk = try vectors.missingVectors(limit: 1, asOf: nil)[0]
chunk.vector = [1, 0]
try vectors.setVectors(updates: [chunk])
let question = Query(text: "due today", code: nil, limit: 5, asOf: nil, exact: false)
guard case .candidates(let id, let ranked) = try vectors.hybrid(query: question, vector: [1, 0], wait: true),
      ranked.first?.keywordRank == 1, ranked.first?.semanticRank == 1
    else { fatalError("Missing channel ranks") }
guard case .supported(.verified, let verified) = try vectors.verify(queryId: id, scores: [0.75]), verified == ranked,
      case .insufficientEvidence = try vectors.verify(queryId: id, scores: [0.25]),
      case .candidates = try vectors.query(query: Query(text: "due", code: nil, limit: 5, asOf: nil, exact: false))
    else { fatalError("Wrong gate decision") }
try vectors.changeGate(gate: nil)
let cleared = try vectors.changeEmbeddingModel(embedding: Embedding(model: "next", dimension: 3))
precondition(cleared == 1)
try vectors.shutdown()
print("Swift hybrid retrieval passed")
