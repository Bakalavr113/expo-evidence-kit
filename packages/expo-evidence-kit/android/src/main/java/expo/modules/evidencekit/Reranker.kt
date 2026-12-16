package expo.modules.evidencekit

import ai.onnxruntime.OnnxTensor
import ai.onnxruntime.OrtEnvironment
import ai.onnxruntime.OrtSession
import expo.modules.evidencekit.rust.PairTokenizer
import expo.modules.evidencekit.rust.StoreException
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.LongBuffer
import java.security.MessageDigest
import java.util.UUID
import kotlin.math.exp

internal class RerankerFailure(val code: String) : Exception(code)

/** Fetches one file into the cache and publishes it only after its SHA-256 matches. */
internal fun downloadModel(cache: File, url: String, sha256: String, bytes: Long, progress: (Long) -> Unit): String {
  if (!url.startsWith("https://") || !Regex("[0-9a-f]{64}").matches(sha256)) throw StoreException.InvalidRequest()
  val folder = File(cache, "evidence-reranker").apply { mkdirs() }
  val target = File(folder, sha256)
  if (target.isFile) {
    val hash = MessageDigest.getInstance("SHA-256")
    target.inputStream().use { input ->
      val buffer = ByteArray(1 shl 16)
      while (true) {
        val n = input.read(buffer)
        if (n < 0) break
        hash.update(buffer, 0, n)
      }
    }
    if (target.length() == bytes && hash.digest().joinToString("") { "%02x".format(it) } == sha256) return target.path
    if (!target.delete()) throw StoreException.Io()
  }
  val staged = File(folder, UUID.randomUUID().toString())
  try {
    val digest = MessageDigest.getInstance("SHA-256")
    try {
      val connection = (URL(url).openConnection() as HttpURLConnection).apply {
        connectTimeout = 30_000
        readTimeout = 60_000
      }
      try {
        if (connection.responseCode != 200) throw RerankerFailure("DOWNLOAD_FAILED")
        connection.inputStream.use { input ->
          staged.outputStream().use { output ->
            val buffer = ByteArray(1 shl 16)
            var received = 0L
            var reported = 0L
            while (true) {
              val count = input.read(buffer)
              if (count < 0) break
              if (received + count > bytes) throw RerankerFailure("CHECKSUM_MISMATCH")
              digest.update(buffer, 0, count)
              output.write(buffer, 0, count)
              received += count
              if (received - reported >= 1 shl 20) progress(received.also { reported = it })
            }
          }
        }
      } finally { connection.disconnect() }
    } catch (_: java.io.IOException) { throw RerankerFailure("DOWNLOAD_FAILED") }
    if (staged.length() != bytes || digest.digest().joinToString("") { "%02x".format(it) } != sha256) throw RerankerFailure("CHECKSUM_MISMATCH")
    if (!staged.renameTo(target)) throw StoreException.Io()
    return target.path
  } finally { staged.delete() }
}

/** Uses ONNX Runtime classes. Touch this class only when [rerankerAvailable] is true. */
internal class Reranker(model: String, tokenizerPath: String) : AutoCloseable {
  private val tokenizer = PairTokenizer(tokenizerPath)
  private val environment = OrtEnvironment.getEnvironment()
  private val session = OrtSession.SessionOptions().use { options ->
    options.setIntraOpNumThreads(2)
    environment.createSession(model, options)
  }

  fun score(question: String, passages: List<String>): List<Double> {
    val pairs = tokenizer.encode(question, passages)
    val shape = longArrayOf(pairs.rows.toLong(), pairs.columns.toLong())
    fun tensor(bytes: ByteArray) = OnnxTensor.createTensor(environment, longs(bytes), shape)
    return tensor(pairs.ids).use { ids ->
      tensor(pairs.mask).use { mask ->
        session.run(mapOf("input_ids" to ids, "attention_mask" to mask)).use { result ->
          val logits = (result[0] as OnnxTensor).floatBuffer
          if (logits.remaining() != passages.size) throw RerankerFailure("INFERENCE_FAILED")
          List(passages.size) { 1 / (1 + exp(-logits[it].toDouble())) }
        }
      }
    }
  }

  override fun close() {
    session.close()
    tokenizer.close()
  }
}

private fun longs(bytes: ByteArray): LongBuffer =
  ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).asLongBuffer()

/** False when the app was built without the `reranker` plugin option. */
internal val rerankerAvailable: Boolean by lazy {
  runCatching { Class.forName("ai.onnxruntime.OrtEnvironment") }.isSuccess
}
