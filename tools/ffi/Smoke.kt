import expo.modules.evidencekit.rust.SimilarityException
import expo.modules.evidencekit.rust.cosineSimilarity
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
}
