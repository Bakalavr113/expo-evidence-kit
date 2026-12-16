package expo.modules.evidencekit

import java.io.File
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

/** Mark closed immediately. Only the cleanup thread waits on native operations. */
internal class Lifetime {
  private val destroyed = AtomicBoolean()
  val closed get() = destroyed.get()

  fun destroy(releaseStore: () -> Unit, releaseModel: () -> Unit) {
    if (!destroyed.compareAndSet(false, true)) return
    thread(name = "evidence-close", isDaemon = true) {
      try { releaseStore() } finally { releaseModel() }
    }
  }
}

internal fun pruneCache(cache: File, keep: List<String>) {
  File(cache, "evidence-reranker").listFiles()?.forEach { file ->
    if (file.name !in keep && !file.delete() && file.exists()) {
      throw java.io.IOException("Cannot remove retired reranker cache file")
    }
  }
}
