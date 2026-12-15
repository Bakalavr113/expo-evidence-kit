package expo.modules.evidencekit

import java.io.File
import expo.modules.evidencekit.rust.*
import expo.modules.kotlin.records.Field
import expo.modules.kotlin.records.Record
import expo.modules.kotlin.Promise
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

private fun residentMB(): Double = runCatching {
  File("/proc/self/status").useLines { lines ->
    lines.first { it.startsWith("VmRSS:") }.substringAfter(":").trim().substringBefore(" ").toDouble() * 1024 / 1_000_000
  }
}.getOrDefault(-1.0)


class InputSection : Record {
  @Field lateinit var text: String
  @Field lateinit var code: String
  @Field lateinit var anchor: String
}

class InputRow : Record {
  @Field lateinit var id: String
  @Field var revision: Double = 0.0
  @Field var section: InputSection? = null
  @Field var effectiveFrom: String? = null

  fun row() = StoredRow(id, revision.toULong(), section?.let { Section(it.text, it.anchor, it.code) })
}

class InputScore : Record {
  @Field lateinit var workspace: String
  @Field lateinit var id: String
  @Field var revision: Double = 0.0
  @Field var score: Double = 0.0

  fun value() = Score(workspace, id, revision.toULong(), score)
}

class InputQuery : Record {
  @Field lateinit var query: String
  @Field var code: String? = null
  @Field var asOf: String? = null
  @Field var exact: Boolean = false
  @Field var limit: Int = 0
}

private typealias Payload = Map<String, Any?>

private fun citation(c: Citation): Payload {
  val hit = mutableMapOf<String, Any?>(
    "workspace" to c.workspace, "id" to c.id, "revision" to c.revision.toDouble(),
    "anchor" to c.anchor, "quote" to c.quote, "code" to c.code,
    "start" to c.start.toDouble(), "end" to c.end.toDouble()
  )
  if (c.score != null) {
    hit["score"] = c.score
    hit["keywordRank"] = c.keywordRank?.toInt()
    hit["semanticRank"] = c.semanticRank?.toInt()
  }
  return hit
}

private fun answer(result: Answer): Payload = when (result) {
  is Answer.Supported -> mapOf("status" to "supported", "hits" to result.hits.map(::citation))
  is Answer.Candidates -> mapOf("status" to "candidates", "queryId" to result.queryId.toDouble(),
                                "hits" to result.hits.map(::citation))
  is Answer.InsufficientEvidence -> buildMap<String, Any?> {
    put("status", "insufficient_evidence")
    put("hits", emptyList<Payload>())
    result.excludedDeleted?.let { put("excludedDeleted", it.toDouble()) }
    result.excludedSuperseded?.let { put("excludedSuperseded", it.toDouble()) }
  }
}

private fun reply(call: () -> Any?): Payload = try {
  mapOf("value" to call())
} catch (error: StoreException) {
  when (error) {
    is StoreException.Busy -> mapOf("error" to "BUSY")
    is StoreException.Closed -> mapOf("error" to "CLOSED")
    is StoreException.Corrupt -> mapOf("error" to "CORRUPT")
    is StoreException.Io -> mapOf("error" to "IO")
    is StoreException.ConfigMismatch -> mapOf("error" to "CONFIG_MISMATCH")
    is StoreException.Unimplemented -> mapOf("error" to "UNIMPLEMENTED")
    is StoreException.InvalidWorkspace -> mapOf("error" to "INVALID_WORKSPACE")
    is StoreException.InvalidCodePrefix -> mapOf("error" to "INVALID_CODE_PREFIX")
    is StoreException.InvalidRequest -> mapOf("error" to "INVALID_REQUEST")
    is StoreException.InvalidQuery -> mapOf("error" to "INVALID_QUERY")
    is StoreException.InvalidDocument -> mapOf("error" to "INVALID_DOCUMENT", "index" to error.index?.toInt())
    is StoreException.Stale -> mapOf("error" to "STALE", "index" to error.index.toInt())
    is StoreException.Conflict -> mapOf("error" to "CONFLICT", "index" to error.index.toInt())
  }
}

class ExpoEvidenceKitModule : Module() {
  private var current: Workspace? = null
  private var generation = 0

  @Synchronized
  private fun runIndex(handle: Int, call: (Workspace) -> Any?): Payload {
    val db = current
    if (handle != generation || db == null) return mapOf("error" to "CLOSED")
    return reply { call(db) }
  }

  @Synchronized
  private fun release() {
    val previous = current
    current = null
    previous?.use { it.shutdown() }
  }

  override fun definition() = ModuleDefinition {
    Name("ExpoEvidenceKit")

    OnDestroy { release() }
    AsyncFunction("openIndex") { name: String, uk: Boolean, prefix: String, alpha: Boolean ->
      synchronized(this@ExpoEvidenceKitModule) {
        reply {
          release()
          val root = requireNotNull(appContext.reactContext).filesDir.absolutePath
          current = openWorkspace(root, name, uk, Pattern(prefix, alpha))
          ++generation
        }
      }
    }
    AsyncFunction("closeIndex") { handle: Int ->
      runIndex(handle) { release(); null }
    }
    AsyncFunction("migrationSkippedCodes") { handle: Int ->
      runIndex(handle) { it.migrationSkippedCodes().toDouble() }
    }
    AsyncFunction("changeCodePattern") { handle: Int, prefix: String, alpha: Boolean ->
      runIndex(handle) { it.changeCodePattern(Pattern(prefix, alpha)).toDouble() }
    }
    AsyncFunction("applyChanges") { handle: Int, rows: List<InputRow> ->
      runIndex(handle) { db ->
        db.apply(rows.map { Change(it.row(), it.effectiveFrom) })
        null
      }
    }
    AsyncFunction("readRow") { handle: Int, id: String, asOf: String? ->
      runIndex(handle) { db ->
        db.read(id, asOf)?.let { row ->
          mapOf("id" to row.id, "revision" to row.revision.toDouble(), "section" to row.section?.let {
            mapOf("text" to it.text, "code" to it.code, "anchor" to it.anchor)
          })
        }
      }
    }
    AsyncFunction("queryIndex") { handle: Int, q: InputQuery ->
      runIndex(handle) { answer(it.query(Query(q.query, q.code, q.limit.toUInt(), q.asOf, q.exact))) }
    }
    AsyncFunction("verify") { handle: Int, id: Double, scores: List<Double> ->
      runIndex(handle) { answer(it.verify(id.toULong(), scores.map(Double::toFloat))) }
    }
    AsyncFunction("rankSnapshot") { name: String, rows: List<InputRow>, keyword: List<InputScore>,
                                    semantic: List<InputScore>?, limit: Int ->
      reply { answer(rankEvidence(name, rows.map { it.row() }, keyword.map { it.value() },
                                   semantic?.map { it.value() }, limit.toUInt())) }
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
