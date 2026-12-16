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
private struct InputVector: Record {
  @Field var id: String
  @Field var revision: Double
  @Field var anchor: String
  @Field var start: Double
  @Field var end: Double
  @Field var vector: [Double]

  func update() throws -> VectorChunk {
    try VectorChunk(id: id, revision: integer(revision), anchor: anchor, start: integer(start),
                    end: integer(end), quote: "", vector: vector.map(Float.init))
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
  var result: Payload = ["workspace": c.workspace, "id": c.id, "revision": Double(c.revision),
    "anchor": c.anchor, "quote": c.quote, "code": c.code, "start": Double(c.start), "end": Double(c.end)]
  result["keywordRank"] = c.keywordRank.map { Int($0) }
  result["semanticRank"] = c.semanticRank.map { Int($0) }
  return result
}
private func answer(_ result: Answer) -> Payload {
  switch result {
  case .supported(let reason, let hits):
    return ["status": "supported", "reason": reason == .exactCode ? "exact_code" : "verified",
            "hits": hits.map(citation)]
  case .candidates(let id, let hits):
    return ["status": "candidates", "queryId": Double(id), "hits": hits.map(citation)]
  case .insufficientEvidence(let deleted, let superseded, let ambiguous):
    var result: Payload = ["status": "insufficient_evidence", "hits": [Payload]()]
    if let deleted { result["excludedDeleted"] = Double(deleted) }
    if let superseded { result["excludedSuperseded"] = Double(superseded) }
    if let ambiguous { result["ambiguousDocuments"] = Double(ambiguous) }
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
    case .ScheduledConflict(let index): code = "SCHEDULED_CONFLICT"
      position = index
    case .HistoryCompacted: code = "HISTORY_COMPACTED"
    }
    var failure: Payload = ["error": code]
    if let position { failure["index"] = Int(position) }
    return failure
  } catch let error as RerankerFailure { return ["error": error.rawValue] }
  catch { return ["error": "IO"] }
}

private struct InputConfig: Record {
  @Field var ukrainian: Bool
  @Field var prefix: String
  @Field var alphanumeric: Bool
  @Field var model: String?
  @Field var dimension: Int?
  @Field var reranker: String?
  @Field var margin: Bool?
  @Field var threshold: Double?

  func config() -> Config {
    Config(ukrainian: ukrainian, pattern: Pattern(prefix: prefix, alphanumeric: alphanumeric),
           embedding: model.map { Embedding(model: $0, dimension: UInt32(clamping: dimension ?? 0)) },
           gate: reranker.map { Gate(reranker: $0, margin: margin ?? false, threshold: Float(threshold ?? .nan)) })
  }
}

/// Loads and scores on its own queue, so a slow model cannot hold up the store.
private final class RerankerHost {
  let queue = DispatchQueue(label: "expo.modules.evidencekit.reranker", qos: .userInitiated)
  private var current: Reranker?
  private var generation = 0

  func open(_ model: String, _ tokenizer: String) -> Payload {
    reply {
      current = nil
      current = try Reranker(model: model, tokenizer: tokenizer)
      generation += 1
      return generation
    }
  }
  func score(_ handle: Int, _ question: String, _ passages: [String]) -> Payload {
    guard let current, handle == generation else { return ["error": "CLOSED"] }
    return reply {
      do { return try current.score(question, passages) }
      catch let error as StoreError { throw error }
      catch { throw RerankerFailure.inference }
    }
  }
  func close(_ handle: Int) -> Payload {
    if handle == generation { current = nil }
    return ["value": NSNull()]
  }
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

  func open(_ name: String, _ config: Config) -> Payload {
    lock.lock()
    defer { lock.unlock() }
    return reply {
      try release()
      let root = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask,
                                            appropriateFor: nil, create: true)
      current = try openWorkspace(root: root.path, name: name, config: config)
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
  private let reranker = RerankerHost()
  public func definition() -> ModuleDefinition {
    Name("ExpoEvidenceKit")

    AsyncFunction("missingVectors") { [session] (handle: Int, limit: Int, date: String?) in
      session.run(handle) { db in
        try db.missingVectors(limit: UInt32(clamping: limit), asOf: date).map { c -> Payload in
          ["id": c.id, "revision": Double(c.revision), "anchor": c.anchor,
           "start": Double(c.start), "end": Double(c.end), "quote": c.quote]
        }
      }
    }
    AsyncFunction("setVectors") { [session] (handle: Int, updates: [InputVector]) in
      session.run(handle) { db in
        try db.setVectors(updates: updates.map { try $0.update() })
        return NSNull()
      }
    }
    AsyncFunction("hybrid") { [session] (handle: Int, q: InputQuery, vector: [Double]?) in
      session.run(handle) { try answer($0.hybrid(query: Query(text: q.query, code: q.code,
        limit: UInt32(clamping: q.limit), asOf: q.asOf, exact: false), vector: vector?.map(Float.init), wait: false)) }
    }
    AsyncFunction("openIndex") { [session] (name: String, config: InputConfig) in
      session.open(name, config.config())
    }
    Events("downloadProgress")
    AsyncFunction("rerankerAvailable") { () -> Bool in Reranker.available }
    AsyncFunction("pruneRerankerCache") { (keep: [String]) in
      reply { try ModelDownload.prune(keeping: keep); return NSNull() }
    }.runOnQueue(reranker.queue)
    AsyncFunction("downloadFile") { [weak self] (url: String, sha256: String, bytes: Int) async -> Payload in
      do {
        let path = try await ModelDownload.fetch(url, sha256: sha256, bytes: bytes) { received in
          self?.sendEvent("downloadProgress", ["url": url, "received": Double(received)])
        }
        return ["value": path]
      } catch { return reply { throw error } }
    }
    AsyncFunction("openReranker") { [reranker] (model: String, tokenizer: String) in
      reranker.open(model, tokenizer)
    }.runOnQueue(reranker.queue)
    AsyncFunction("scorePairs") { [reranker] (handle: Int, question: String, passages: [String]) in
      reranker.score(handle, question, passages)
    }.runOnQueue(reranker.queue)
    AsyncFunction("closeReranker") { [reranker] (handle: Int) in
      reranker.close(handle)
    }.runOnQueue(reranker.queue)
    AsyncFunction("closeIndex") { [session] (handle: Int) in
      session.close(handle)
    }
    AsyncFunction("migrationSkippedCodes") { [session] (handle: Int) in
      session.run(handle) { try Double($0.migrationSkippedCodes()) }
    }
    AsyncFunction("changeGate") { [session] (handle: Int, name: String?, margin: Bool, threshold: Double) in
      session.run(handle) { db in
        try db.changeGate(gate: name.map { Gate(reranker: $0, margin: margin, threshold: Float(threshold)) })
        return NSNull()
      }
    }
    AsyncFunction("changeEmbeddingModel") { [session] (handle: Int, model: String, dimension: Int) in
      session.run(handle) { db in
        try Double(db.changeEmbeddingModel(embedding: Embedding(model: model, dimension: UInt32(clamping: dimension))))
      }
    }
    AsyncFunction("changeCodePattern") { [session] (handle: Int, prefix: String, alpha: Bool) in
      session.run(handle) { try Double($0.changeCodePattern(pattern: Pattern(prefix: prefix, alphanumeric: alpha))) }
    }
    AsyncFunction("applyChanges") { [session] (handle: Int, rows: [InputRow], supersede: Bool) in
      session.run(handle) { db in
        try db.apply(changes: rows.map { Change(row: try $0.row(), effectiveFrom: $0.effectiveFrom) },
                     supersedeScheduled: supersede)
        return NSNull()
      }
    }
    AsyncFunction("compact") { [session] (handle: Int, asOf: String) in
      session.run(handle) { try Double($0.compact(asOf: asOf)) }
    }
    AsyncFunction("deleteV1Archive") { [session] (handle: Int) in
      session.run(handle) { try $0.deleteV1Archive() }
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
