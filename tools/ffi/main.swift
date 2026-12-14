let score = try cosineSimilarity(left: [1, 0, 0], right: [0.8, 0.6, 0])
precondition(abs(score - 0.8) < 1e-6)
do {
    _ = try cosineSimilarity(left: [1], right: [1, 2])
    fatalError("Expected mismatched dimensions")
} catch SimilarityError.DimensionMismatch(let left, let right) {
    precondition(left == 1 && right == 2)
}
print("Swift passed: cosine = \(score), dimension mismatch = (1, 2)")
