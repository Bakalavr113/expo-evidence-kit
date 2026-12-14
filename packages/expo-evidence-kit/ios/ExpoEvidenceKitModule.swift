import ExpoModulesCore

public class ExpoEvidenceKitModule: Module {
  public func definition() -> ModuleDefinition {
    Name("ExpoEvidenceKit")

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
