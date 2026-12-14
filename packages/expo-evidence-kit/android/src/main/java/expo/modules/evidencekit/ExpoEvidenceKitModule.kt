package expo.modules.evidencekit

import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

class ExpoEvidenceKitModule : Module() {
  override fun definition() = ModuleDefinition {
    Name("ExpoEvidenceKit")

    AsyncFunction("probeAsync") { text: String ->
      mapOf("platform" to "android", "text" to text)
    }
  }
}
