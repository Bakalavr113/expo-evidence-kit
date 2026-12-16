package expo.modules.evidencekit

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

fun main() {
  val cache = kotlin.io.path.createTempDirectory().toFile()
  try {
    val folder = cache.resolve("evidence-reranker").apply { mkdirs() }
    val keep = "a".repeat(64)
    listOf(keep, "b".repeat(64), java.util.UUID.randomUUID().toString()).forEach {
      folder.resolve(it).writeText("fixture")
    }
    pruneCache(cache, listOf(keep))
    check(folder.list()!!.toList() == listOf(keep))
    pruneCache(cache, emptyList())
    check(folder.list()!!.isEmpty())
  } finally { cache.deleteRecursively() }

  for (busyStore in listOf(true, false)) {
    val lifetime = Lifetime()
    val returned = CountDownLatch(1)
    val cleaned = CountDownLatch(2)
    val busy = Any()
    val release = { synchronized(busy) { cleaned.countDown() } }
    val fast = { cleaned.countDown() }
    synchronized(busy) {
      thread {
        if (busyStore) lifetime.destroy(release, fast) else lifetime.destroy(fast, release)
        returned.countDown()
      }
      check(returned.await(1, TimeUnit.SECONDS)) { "destroy waited for a native monitor" }
    }
    check(cleaned.await(2, TimeUnit.SECONDS))
  }
}
