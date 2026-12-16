package expo.modules.evidencekit

import expo.modules.evidencekit.rust.StoreException
import java.io.File
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

/** Mark closed immediately. Only the cleanup thread waits on native operations. */
internal class Lifetime {
  private val destroyed = AtomicBoolean()
  val closed get() = destroyed.get()

  private companion object {
    val releasingStores = AtomicInteger()
  }

  // Called on Dispatchers.IO. Never wait for another active owner's workspace.
  fun <T> openAfterReload(open: () -> T): T {
    val deadline = System.nanoTime() + 1_000_000_000L
    while (true) {
      if (closed) throw StoreException.Closed()
      val retiring = releasingStores.get() > 0
      try {
        return open()
      } catch (busy: StoreException.Busy) {
        if (!retiring || System.nanoTime() >= deadline) throw busy
        Thread.sleep(20)
      }
    }
  }

  fun destroy(releaseStore: () -> Unit, releaseModel: () -> Unit) {
    if (!destroyed.compareAndSet(false, true)) return
    releasingStores.incrementAndGet()
    thread(name = "evidence-close", isDaemon = true) {
      try {
        releaseStore()
      } finally {
        releasingStores.decrementAndGet()
        releaseModel()
      }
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
