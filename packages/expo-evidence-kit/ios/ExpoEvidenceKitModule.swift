import ExpoModulesCore

public class ExpoEvidenceKitModule: Module {
  public func definition() -> ModuleDefinition {
    Name("ExpoEvidenceKit")

    AsyncFunction("probeAsync") { (text: String) -> [String: String] in
      return ["platform": "ios", "text": text]
    }
  }
}
