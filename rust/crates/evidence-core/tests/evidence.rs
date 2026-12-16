use evidence_core::evidence::reciprocal_rank_fusion as fuse;
#[test]
fn consensus_beats_single_channel_and_duplicates_vote_once() {
    let hits = fuse([1, 1, 3], [4, 3]);
    assert_eq!(hits, fuse([1, 3], [4, 3]));
    assert_eq!(hits[0].0, 3);
    let trace = hits[0].1;
    assert_eq!(trace.score(), 2. / 62.);
    assert_eq!(
        (trace.keyword_rank, trace.semantic_rank),
        (Some(2), Some(2))
    );
    assert_eq!(hits[1].0, 1);
    assert_eq!(hits[1].1.score(), 1. / 61.);
    assert_eq!(fuse([1], [])[0].1.semantic_rank, None);
}
#[test]
fn repeated_votes_keep_ranks_dense_under_load() {
    let duplicates = std::iter::repeat_n(1, 100_000).chain([3]);
    assert_eq!(fuse(duplicates, [3]), fuse([1, 3], [3]));
}
