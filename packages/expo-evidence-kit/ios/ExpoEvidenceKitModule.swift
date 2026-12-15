import ExpoModulesCore
import Foundation

// Process resident memory, including the JS runtime and UI.
private func residentMB() -> Double {
  var info = mach_task_basic_info()
  var count = mach_msg_type_number_t(MemoryLayout.size(ofValue: info) / MemoryLayout<integer_t>.size)
  let capacity = Int(count)
  let status = withUnsafeMutablePointer(to: &info) {
    $0.withMemoryRebound(to: integer_t.self, capacity: capacity) {
      task_info(mach_task_self_, task_flavor_t(MACH_TASK_BASIC_INFO), $0, &count)
    }
  }
  return status == KERN_SUCCESS ? Double(info.resident_size) / 1_000_000 : -1
}


private struct InputSection: Record {
  @Field var text: String
  @Field var code: String
  @Field var anchor: String
}
private struct InputRow: Record {
  @Field var id: String
  @Field var revision: Double
  @Field var section: InputSection?
  @Field var effectiveFrom: String?

  func row() throws -> StoredRow {
    StoredRow(id: id, revision: try integer(revision),
              section: section.map { Section(text: $0.text, anchor: $0.anchor, code: $0.code) })
  }
}
private func integer(_ value: Double) throws -> UInt64 {
  guard let n = UInt64(exactly: value), n <= 9007199254740991 else { throw StoreError.InvalidRequest }
  return n
}
private struct InputScore: Record {
  @Field var workspace: String
  @Field var id: String
  @Field var revision: Double
  @Field var score: Double

  func value() throws -> Score {
    Score(workspace: workspace, id: id, revision: try integer(revision), score: score)
  }
}
private struct InputQuery: Record {
  @Field var query: String
  @Field var code: String?
  @Field var limit: Int
  @Field var exact: Bool
  @Field var asOf: String?
}

private typealias Payload = [String: Any]
private func citation(_ c: Citation) -> Payload {
  var hit: Payload = ["workspace": c.workspace, "id": c.id, "revision": Double(c.revision),
    "anchor": c.anchor, "quote": c.quote, "code": c.code, "start": Double(c.start), "end": Double(c.end)]
  if let score = c.score {
    hit["score"] = score
    hit["keywordRank"] = c.keywordRank.map { Int($0) } as Any? ?? NSNull()
    hit["semanticRank"] = c.semanticRank.map { Int($0) } as Any? ?? NSNull()
  }
  return hit
}
private func answer(_ result: Answer) -> Payload {
  switch result {
  case .supported(let hits): return ["status": "supported", "hits": hits.map(citation)]
  case .candidates(let id, let hits):
    return ["status": "candidates", "queryId": Double(id), "hits": hits.map(citation)]
  case .insufficientEvidence(let deleted, let superseded):
    var result: Payload = ["status": "insufficient_evidence", "hits": [Payload]()]
    if let deleted { result["excludedDeleted"] = Double(deleted) }
    if let superseded { result["excludedSuperseded"] = Double(superseded) }
    return result
  }
}
private func reply(_ call: () throws -> Any) -> Payload {
  do { return ["value": try call()] }
  catch let error as StoreError {
    var position: UInt32?
    let code: String
    switch error {
    case .Busy: code = "BUSY"
    case .Closed: code = "CLOSED"
    case .Corrupt: code = "CORRUPT"
    case .Io: code = "IO"
    case .ConfigMismatch: code = "CONFIG_MISMATCH"
    case .Unimplemented: code = "UNIMPLEMENTED"
    case .InvalidWorkspace: code = "INVALID_WORKSPACE"
    case .InvalidCodePrefix: code = "INVALID_CODE_PREFIX"
    case .InvalidRequest: code = "INVALID_REQUEST"
    case .InvalidQuery: code = "INVALID_QUERY"
    case .InvalidDocument(let index): code = "INVALID_DOCUMENT"
      position = index
    case .Stale(let index): code = "STALE"
      position = index
    case .Conflict(let index): code = "CONFLICT"
      position = index
    }
    var failure: Payload = ["error": code]
    if let position { failure["index"] = Int(position) }
    return failure
  } catch { return ["error": "IO"] }
}

private final class Session {
  private let lock = NSLock()
  private var current: Workspace?
  private var generation = 0

  private func release() throws {
    let previous = current
    current = nil
    try previous?.shutdown()
  }

  func close(_ handle: Int) -> Payload {
    run(handle) { _ in
      try release()
      return NSNull()
    }
  }

  func open(_ name: String, _ ukrainian: Bool, _ pattern: Pattern) -> Payload {
    lock.lock()
    defer { lock.unlock() }
    return reply {
      try release()
      let root = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask,
                                            appropriateFor: nil, create: true)
      current = try openWorkspace(root: root.path, name: name, ukrainian: ukrainian, pattern: pattern)
      generation += 1
      return generation
    }
  }
  func run(_ handle: Int, _ call: (Workspace) throws -> Any) -> Payload {
    lock.lock()
    defer { lock.unlock() }
    guard let current, generation == handle else { return ["error": "CLOSED"] }
    return reply { try call(current) }
  }
}

public class ExpoEvidenceKitModule: Module {
  private let session = Session()
  public func definition() -> ModuleDefinition {
    Name("ExpoEvidenceKit")

    AsyncFunction("openIndex") { [session] (name: String, uk: Bool, prefix: String, alpha: Bool) in
      session.open(name, uk, Pattern(prefix: prefix, alphanumeric: alpha))
    }
    AsyncFunction("closeIndex") { [session] (handle: Int) in
      session.close(handle)
    }
    AsyncFunction("migrationSkippedCodes") { [session] (handle: Int) in
      session.run(handle) { try Double($0.migrationSkippedCodes()) }
    }
    AsyncFunction("changeCodePattern") { [session] (handle: Int, prefix: String, alpha: Bool) in
      session.run(handle) { try Double($0.changeCodePattern(pattern: Pattern(prefix: prefix, alphanumeric: alpha))) }
    }
    AsyncFunction("applyChanges") { [session] (handle: Int, rows: [InputRow]) in
      session.run(handle) { db in
        try db.apply(changes: rows.map { Change(row: try $0.row(), effectiveFrom: $0.effectiveFrom) })
        return NSNull()
      }
    }
    AsyncFunction("readRow") { [session] (handle: Int, id: String, asOf: String?) in
      session.run(handle) { db -> Any in
        guard let row = try db.read(id: id, asOf: asOf) else { return NSNull() }
        var result: Payload = ["id": row.id, "revision": Double(row.revision), "section": NSNull()]
        if let s = row.section { result["section"] = ["text": s.text, "code": s.code, "anchor": s.anchor] }
        return result
      }
    }
    AsyncFunction("queryIndex") { [session] (handle: Int, q: InputQuery) in
      session.run(handle) { try answer($0.query(query: Query(text: q.query, code: q.code,
        limit: UInt32(clamping: q.limit), asOf: q.asOf, exact: q.exact))) }
    }
    AsyncFunction("verify") { [session] (handle: Int, id: Double, scores: [Double]) in
      session.run(handle) { try answer($0.verify(queryId: integer(id), scores: scores.map(Float.init))) }
    }
    AsyncFunction("rankSnapshot") { (name: String, rows: [InputRow], keyword: [InputScore],
                                    semantic: [InputScore]?, limit: Int) in
      reply { try answer(rankEvidence(workspace: name, rows: rows.map { try $0.row() },
        keyword: keyword.map { try $0.value() }, semantic: semantic?.map { try $0.value() },
        limit: UInt32(clamping: limit))) }
    }

    AsyncFunction("residentMB") { () -> Double in residentMB() }

    AsyncFunction("benchmarkBatch") { (index: Int) throws -> [String: Any] in
      guard (0..<250).contains(index) else { throw Exception(name: "InvalidBatch", description: "Invalid batch") }
      let batch = BenchmarkBatch(batch: UInt32(index))
      let memory = residentMB()
      let samples = batch.run().map { sample -> [String: Any] in
        ["milliseconds": sample.milliseconds, "ids": sample.ids, "scores": sample.scores]
      }
      return ["memory": memory, "samples": samples]
    }

    AsyncFunction("cosineSimilarity") { (left: [Double], right: [Double], promise: Promise) in
      do {
        let score = try cosineSimilarity(left: left.map(Float.init), right: right.map(Float.init))
        promise.resolve(score)
      } catch let error as SimilarityError {
        let code: String
        switch error {
        case .Empty: code = "ERR_EMPTY_VECTOR"
        case .DimensionMismatch: code = "ERR_DIMENSION_MISMATCH"
        case .NonFinite: code = "ERR_NON_FINITE"
        case .ZeroMagnitude: code = "ERR_ZERO_MAGNITUDE"
        }
        promise.reject(code, String(describing: error))
      } catch {
        promise.reject("ERR_EVIDENCE_FFI", String(describing: error))
      }
    }

    AsyncFunction("probeAsync") { (text: String) -> [String: String] in
      return ["platform": "ios", "text": text]
    }
  }
}
