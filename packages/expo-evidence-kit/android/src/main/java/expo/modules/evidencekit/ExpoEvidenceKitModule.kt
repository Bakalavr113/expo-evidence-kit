package expo.modules.evidencekit

import expo.modules.evidencekit.rust.SimilarityException
import expo.modules.evidencekit.rust.cosineSimilarity
import expo.modules.kotlin.Promise
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

class ExpoEvidenceKitModule : Module() {
  override fun definition() = ModuleDefinition {
    Name("ExpoEvidenceKit")

    AsyncFunction("cosineSimilarity") { left: List<Double>, right: List<Double>, promise: Promise ->
      try {
        promise.resolve(cosineSimilarity(left.map { it.toFloat() }, right.map { it.toFloat() }))
      } catch (error: SimilarityException) {
        val code = when (error) {
          is SimilarityException.Empty -> "ERR_EMPTY_VECTOR"
          is SimilarityException.DimensionMismatch -> "ERR_DIMENSION_MISMATCH"
          is SimilarityException.NonFinite -> "ERR_NON_FINITE"
          is SimilarityException.ZeroMagnitude -> "ERR_ZERO_MAGNITUDE"
        }
        promise.reject(code, error.message, error)
      }
    }

    AsyncFunction("probeAsync") { text: String ->
      mapOf("platform" to "android", "text" to text)
    }
  }
}
