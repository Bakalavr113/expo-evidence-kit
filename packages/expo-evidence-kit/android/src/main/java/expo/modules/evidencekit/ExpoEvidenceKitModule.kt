package expo.modules.evidencekit

import java.io.File
import expo.modules.evidencekit.rust.*
import expo.modules.kotlin.records.Field
import expo.modules.kotlin.records.Record
import expo.modules.kotlin.Promise
import expo.modules.kotlin.functions.Coroutine
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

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

class InputVector : Record {
  @Field lateinit var id: String
  @Field var revision: Double = 0.0
  @Field lateinit var anchor: String
  @Field var start: Double = 0.0
  @Field var end: Double = 0.0
  @Field lateinit var vector: List<Double>

  fun update() = VectorChunk(id, revision.toULong(), anchor, start.toULong(), end.toULong(),
                             "", vector.map { it.toFloat() })
}

class InputQuery : Record {
  @Field lateinit var query: String
  @Field var code: String? = null
  @Field var asOf: String? = null
  @Field var exact: Boolean = false
  @Field var limit: Int = 0
}

private typealias Payload = Map<String, Any?>

private fun citation(c: Citation): Payload = buildMap {
  put("workspace", c.workspace)
  put("id", c.id)
  put("revision", c.revision.toDouble())
  put("anchor", c.anchor)
  put("quote", c.quote)
  put("code", c.code)
  put("start", c.start.toDouble())
  put("end", c.end.toDouble())
  // Leave an absent rank undefined in JavaScript, as on iOS.
  c.keywordRank?.let { put("keywordRank", it.toInt()) }
  c.semanticRank?.let { put("semanticRank", it.toInt()) }
}

private fun answer(result: Answer): Payload = when (result) {
  is Answer.Supported -> mapOf("status" to "supported", "hits" to result.hits.map(::citation),
    "reason" to if (result.reason == Reason.EXACT_CODE) "exact_code" else "verified")
  is Answer.Candidates -> mapOf("status" to "candidates", "queryId" to result.queryId.toDouble(),
                                "hits" to result.hits.map(::citation))
  is Answer.InsufficientEvidence -> buildMap<String, Any?> {
    put("status", "insufficient_evidence")
    put("hits", emptyList<Payload>())
    result.excludedDeleted?.let { put("excludedDeleted", it.toDouble()) }
    result.excludedSuperseded?.let { put("excludedSuperseded", it.toDouble()) }
    result.ambiguous?.let { put("ambiguousDocuments", it.toDouble()) }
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
    is StoreException.InvalidWorkspace -> mapOf("error" to "INVALID_WORKSPACE")
    is StoreException.InvalidCodePrefix -> mapOf("error" to "INVALID_CODE_PREFIX")
    is StoreException.InvalidRequest -> mapOf("error" to "INVALID_REQUEST")
    is StoreException.InvalidQuery -> mapOf("error" to "INVALID_QUERY")
    is StoreException.InvalidDocument -> mapOf("error" to "INVALID_DOCUMENT", "index" to error.index?.toInt())
    is StoreException.Stale -> mapOf("error" to "STALE", "index" to error.index.toInt())
    is StoreException.Conflict -> mapOf("error" to "CONFLICT", "index" to error.index.toInt())
    is StoreException.ScheduledConflict ->
      mapOf("error" to "SCHEDULED_CONFLICT", "index" to error.index.toInt())
    is StoreException.HistoryCompacted -> mapOf("error" to "HISTORY_COMPACTED")
  }
} catch (error: RerankerFailure) {
  mapOf("error" to error.code)
}

class InputConfig : Record {
  @Field var ukrainian: Boolean = false
  @Field lateinit var prefix: String
  @Field var alphanumeric: Boolean = false
  @Field var model: String? = null
  @Field var dimension: Int? = null
  @Field var reranker: String? = null
  @Field var margin: Boolean? = null
  @Field var threshold: Double? = null

  fun config() = Config(
    ukrainian, Pattern(prefix, alphanumeric),
    model?.let { Embedding(it, (dimension ?: 0).toUInt()) },
    reranker?.let { Gate(it, margin ?: false, (threshold ?: Double.NaN).toFloat()) }
  )
}

/** Loads and scores under its own lock, so a slow model cannot hold up the store. */
private class RerankerHost(private val lifetime: Lifetime) {
  private var current: Reranker? = null
  private var generation = 0

  @Synchronized
  fun open(model: String, tokenizer: String): Payload = reply {
    if (lifetime.closed) throw StoreException.Closed()
    if (!rerankerAvailable) throw RerankerFailure("RERANKER_UNAVAILABLE")
    release()
    current = try { Reranker(model, tokenizer) } catch (error: StoreException) { throw error }
      catch (_: Exception) { throw RerankerFailure("INFERENCE_FAILED") }
    ++generation
  }

  @Synchronized
  fun score(handle: Int, question: String, passages: List<String>): Payload {
    val reranker = current
    if (lifetime.closed || handle != generation || reranker == null) return mapOf("error" to "CLOSED")
    return reply {
      try { reranker.score(question, passages) } catch (error: StoreException) { throw error }
        catch (_: Exception) { throw RerankerFailure("INFERENCE_FAILED") }
    }
  }

  @Synchronized
  fun close(handle: Int): Payload {
    if (handle == generation) release()
    return mapOf("value" to null)
  }

  @Synchronized
  fun release() {
    val previous = current
    current = null
    previous?.close()
  }
}

class ExpoEvidenceKitModule : Module() {
  private var current: Workspace? = null
  private var generation = 0
  private val lifetime = Lifetime()
  private val reranker = RerankerHost(lifetime)

  @Synchronized
  private fun runIndex(handle: Int, call: (Workspace) -> Any?): Payload {
    val db = current
    if (lifetime.closed || handle != generation || db == null) return mapOf("error" to "CLOSED")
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

    OnDestroy {
      lifetime.destroy(::release, reranker::release)
    }
    Events("downloadProgress")
    AsyncFunction("rerankerAvailable") { rerankerAvailable }
    AsyncFunction("pruneRerankerCache") Coroutine { keep: List<String> ->
      withContext(Dispatchers.IO) {
        reply {
          try { pruneCache(requireNotNull(appContext.reactContext).cacheDir, keep) }
          catch (_: java.io.IOException) { throw StoreException.Io() }
          null
        }
      }
    }
    AsyncFunction("downloadFile") Coroutine { url: String, sha256: String, bytes: Double ->
      withContext(Dispatchers.IO) {
        val cache = requireNotNull(appContext.reactContext).cacheDir
        reply {
          downloadModel(cache, url, sha256, bytes.toLong()) {
            sendEvent("downloadProgress", mapOf("url" to url, "received" to it.toDouble()))
          }
        }
      }
    }
    AsyncFunction("openReranker") Coroutine { model: String, tokenizer: String ->
      withContext(Dispatchers.IO) { reranker.open(model, tokenizer) }
    }
    AsyncFunction("scorePairs") Coroutine { handle: Int, question: String, passages: List<String> ->
      withContext(Dispatchers.IO) { reranker.score(handle, question, passages) }
    }
    AsyncFunction("closeReranker") Coroutine { handle: Int ->
      withContext(Dispatchers.IO) { reranker.close(handle) }
    }
    AsyncFunction("missingVectors") { handle: Int, limit: Int, date: String? ->
      runIndex(handle) { db ->
        db.missingVectors(limit.toUInt(), date).map { c ->
          mapOf("id" to c.id, "revision" to c.revision.toDouble(), "anchor" to c.anchor,
                "start" to c.start.toDouble(), "end" to c.end.toDouble(), "quote" to c.quote)
        }
      }
    }
    AsyncFunction("setVectors") { handle: Int, updates: List<InputVector> ->
      runIndex(handle) { db -> db.setVectors(updates.map { it.update() }); null }
    }
    AsyncFunction("hybrid") { handle: Int, q: InputQuery, vector: List<Double>? ->
      runIndex(handle) { db ->
        answer(db.hybrid(Query(q.query, q.code, q.limit.toUInt(), q.asOf, false),
                         vector?.map { it.toFloat() }, false))
      }
    }
    AsyncFunction("openIndex") { name: String, config: InputConfig ->
      synchronized(this@ExpoEvidenceKitModule) {
        reply {
          if (lifetime.closed) throw StoreException.Closed()
          release()
          val root = requireNotNull(appContext.reactContext).filesDir.absolutePath
          current = openWorkspace(root, name, config.config())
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
    AsyncFunction("changeGate") { handle: Int, name: String?, margin: Boolean, threshold: Double ->
      runIndex(handle) { db ->
        db.changeGate(name?.let { Gate(it, margin, threshold.toFloat()) })
        null
      }
    }
    AsyncFunction("changeEmbeddingModel") { handle: Int, model: String, dimension: Int ->
      runIndex(handle) { it.changeEmbeddingModel(Embedding(model, dimension.toUInt())).toDouble() }
    }
    AsyncFunction("changeCodePattern") { handle: Int, prefix: String, alpha: Boolean ->
      runIndex(handle) { it.changeCodePattern(Pattern(prefix, alpha)).toDouble() }
    }
    AsyncFunction("applyChanges") { handle: Int, rows: List<InputRow>, supersede: Boolean ->
      runIndex(handle) { db ->
        db.apply(rows.map { Change(it.row(), it.effectiveFrom) }, supersede)
        null
      }
    }
    AsyncFunction("compact") { handle: Int, asOf: String ->
      runIndex(handle) { it.compact(asOf).toDouble() }
    }
    AsyncFunction("deleteV1Archive") { handle: Int ->
      runIndex(handle) { it.deleteV1Archive() }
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
