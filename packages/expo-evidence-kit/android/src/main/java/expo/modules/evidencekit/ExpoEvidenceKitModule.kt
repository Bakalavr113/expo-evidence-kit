package expo.modules.evidencekit

import java.io.File
import expo.modules.evidencekit.rust.SearchSession
import expo.modules.evidencekit.rust.BenchmarkBatch
import expo.modules.evidencekit.rust.SimilarityException
import expo.modules.evidencekit.rust.cosineSimilarity
import expo.modules.kotlin.Promise
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

private fun residentMB(): Double = runCatching {
  File("/proc/self/status").useLines { lines ->
    lines.first { it.startsWith("VmRSS:") }.substringAfter(":").trim().substringBefore(" ").toDouble() * 1024 / 1_000_000
  }
}.getOrDefault(-1.0)

class ExpoEvidenceKitModule : Module() {
  private val session = SearchSession()

  override fun definition() = ModuleDefinition {
    Name("ExpoEvidenceKit")

    OnDestroy { session.close() }
    AsyncFunction("searchRequest") { request: String ->
      val root = requireNotNull(appContext.reactContext).filesDir.absolutePath
      session.execute(root, request)
    }

    AsyncFunction("residentMB") { residentMB() }

    AsyncFunction("benchmarkBatch") { index: Int ->
      require(index in 0 until 250)
      BenchmarkBatch(index.toUInt()).use { batch ->
        val memory = residentMB()
        val samples = batch.run().map { sample ->
          mapOf("milliseconds" to sample.milliseconds, "ids" to sample.ids, "scores" to sample.scores)
        }
        mapOf("memory" to memory, "samples" to samples)
      }
    }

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
