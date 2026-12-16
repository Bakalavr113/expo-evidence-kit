import expo.modules.evidencekit.Lifetime
import java.util.concurrent.CountDownLatch
import kotlin.concurrent.thread
import expo.modules.evidencekit.rust.*
import kotlin.io.path.createTempDirectory
import kotlin.math.abs

fun main() {
    val score = cosineSimilarity(listOf(1f, 0f, 0f), listOf(0.8f, 0.6f, 0f))
    check(abs(score - 0.8) < 1e-6)
    try {
        cosineSimilarity(listOf(1f), listOf(1f, 2f))
        error("Expected mismatched dimensions")
    } catch (e: SimilarityException.DimensionMismatch) {
        check(e.left == 1uL && e.right == 2uL)
    }
    println("Kotlin passed: cosine = $score, dimension mismatch = (1, 2)")

    val root = createTempDirectory().toFile()
    try {
        reloadDuringCall(root.path)
        openWorkspace(root.path, "smoke", Config(false, Pattern("PO-", true), null, null)).use { db ->
            fun change(id: String, text: String) =
                Change(StoredRow(id, 1uL, Section(text, "page", "PO-A1")), null)
            db.apply(listOf(change("a", "Due")), false)
            try {
                db.apply(listOf(change("b", "Later"), change("a", "Changed")), false)
                error("Expected conflict")
            } catch (e: StoreException.Conflict) { check(e.index == 1u) }
            check(db.read("b", null) == null)
            val answer = db.query(Query("PO-A1", null, 1u, null, true))
            check(answer is Answer.Supported && answer.reason == Reason.EXACT_CODE && answer.hits.single().quote == "Due")
            db.shutdown()
        }
        openWorkspace(root.path, "smoke", Config(false, Pattern("PO-", true), Embedding("fixture", 2u), Gate("fixture", false, 0.5f))).use { db ->
            val chunk = db.missingVectors(1u, null).single()
            db.setVectors(listOf(chunk.copy(vector = listOf(1f, 0f))))
            val question = Query("due today", null, 5u, null, false)
            val answer = db.hybrid(question, listOf(1f, 0f), true)
            check(answer is Answer.Candidates)
            check(answer.hits.single().keywordRank == 1u && answer.hits.single().semanticRank == 1u)
            val verified = db.verify(answer.queryId, listOf(0.75f))
            check(verified is Answer.Supported && verified.reason == Reason.VERIFIED && verified.hits == answer.hits)
            check(db.verify(answer.queryId, listOf(0.25f)) is Answer.InsufficientEvidence)
            check(db.query(Query("due", null, 5u, null, false)) is Answer.Candidates)
            db.changeGate(null)
            check(db.changeEmbeddingModel(Embedding("next", 3u)) == 1uL)
            db.shutdown()
        }
        println("Kotlin hybrid retrieval passed")
    } finally { root.deleteRecursively() }
    println("Kotlin typed workspace passed")
}

// Simulate the native side of a JS reload during a synchronized module call.
private fun reloadDuringCall(root: String) {
    val config = Config(false, Pattern("PO-", true), null, null)
    val old = Lifetime()
    val db = openWorkspace(root, "reload", config)
    val started = CountDownLatch(1)
    val attempted = CountDownLatch(1)
    val monitor = Any()
    val call = thread {
        synchronized(monitor) {
            db.read("doc", null)
            started.countDown()
            attempted.await()
            Thread.sleep(100)
        }
    }
    started.await()
    old.destroy({ synchronized(monitor) { db.use { it.shutdown() } } }, {})
    val next = Lifetime()
    next.openAfterReload {
        attempted.countDown()
        openWorkspace(root, "reload", config)
    }.use { it.shutdown() }
    call.join()
}
