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

public class ExpoEvidenceKitModule: Module {
  private let session = SearchSession()

  public func definition() -> ModuleDefinition {
    Name("ExpoEvidenceKit")

    AsyncFunction("searchRequest") { [session] (request: String) throws -> String in
      let root = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask,
                                            appropriateFor: nil, create: true)
      return session.execute(root: root.path, request: request)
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
