use evidence_core::{
    store::*,
    vector::{VectorError, dot_product, normalize},
};

fn store(name: &str) -> VectorStore {
    VectorStore::new(WorkspaceId(name.into()), 2).unwrap()
}
fn id(name: &str) -> DocumentId {
    DocumentId(name.into())
}
const X: [f32; 2] = [1., 0.];
const Y: [f32; 2] = [0., 1.];

#[test]
fn isolated_accounts_and_replacement() {
    let mut a = store("hotel");
    let mut b = store("restaurant");
    for s in [&mut a, &mut b] {
        s.upsert(id("terms"), 1, "original", &X).unwrap();
        s.upsert(id("terms"), 1, "original", &X).unwrap();
        assert_eq!(s.search(&X, 5).unwrap().len(), 1);
    }
    assert_eq!(
        a.upsert(id("terms"), 1, "changed", &Y),
        Err(StoreError::Conflict)
    );
    a.upsert(id("terms"), 2, "changed", &Y).unwrap();
    assert_eq!(
        a.upsert(id("terms"), 1, "original", &X),
        Err(StoreError::Stale)
    );
    assert_eq!(a.remove(id("terms"), 1), Err(StoreError::Stale));
    let hits = a.search(&X, 5).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].revision, hits[0].score), (2, 0.));
    a.remove(id("terms"), 3).unwrap();
    assert!(a.search(&X, 1).unwrap().is_empty());
    let other = b.search(&X, 1).unwrap();
    assert_eq!(other[0].workspace, &WorkspaceId("restaurant".into()));
    assert_eq!((other[0].revision, other[0].score), (1, 1.));
}

#[test]
fn tombstone_before_import() {
    let mut s = store("a");
    for _ in 0..2 {
        s.remove(id("x"), 3).unwrap();
    }
    assert_eq!(s.upsert(id("x"), 2, "h", &X), Err(StoreError::Stale));
    assert_eq!(s.upsert(id("x"), 3, "h", &X), Err(StoreError::Conflict));
    s.upsert(id("x"), 4, "h", &X).unwrap();
    assert_eq!(s.remove(id("x"), 4), Err(StoreError::Conflict));
    assert_eq!(s.search(&X, 1).unwrap()[0].revision, 4);
}

#[test]
fn invalid_inputs_cannot_replace_a_document() {
    assert!(VectorStore::new(WorkspaceId("a".into()), 0).is_err());
    let mut s = store("a");
    assert_eq!(s.search(&X, 0), Err(StoreError::ZeroLimit));
    s.upsert(id("x"), 1, "a", &X).unwrap();
    for v in [
        &[][..],
        &[1.],
        &[0., 0.],
        &[f32::NAN, 0.],
        &[0., f32::INFINITY],
    ] {
        assert!(s.upsert(id("x"), 2, "b", v).is_err());
        assert!(s.search(v, 5).is_err());
    }
    assert_eq!(
        s.search(&[0., 0.], 1),
        Err(StoreError::Vector(VectorError::ZeroMagnitude))
    );
    assert_eq!(s.search(&X, 1).unwrap()[0].revision, 1);
}

#[test]
fn normalized_scores_ties_and_limits() {
    let mut s = store("a");
    for (key, v) in [
        ("z", X),
        ("b", [9., 0.]),
        ("c", [30., 40.]),
        ("a", X),
        ("d", [-1., 0.]),
    ] {
        s.upsert(id(key), 1, "h", &v).unwrap();
    }
    let hits = s.search(&[2., 0.], usize::MAX).unwrap();
    assert_eq!(
        hits.iter()
            .map(|h| h.document.0.as_str())
            .collect::<Vec<_>>(),
        ["a", "b", "z", "c", "d"]
    );
    assert_eq!(hits[4].score, -1.);
    for k in 1..=5 {
        assert_eq!(s.search(&X, k).unwrap(), hits[..k]);
    }
}

#[test]
fn bounded_selection_matches_full_sort() {
    let mut s = store("a");
    let mut all = Vec::new();
    for i in (1..=100).rev() {
        let key = format!("{i:03}");
        let v = [(i % 13) as f32 - 6., 1.];
        s.upsert(id(&key), 1, "v", &v).unwrap();
        if i % 5 == 0 {
            s.remove(id(&key), 2).unwrap();
        } else {
            let score = evidence_core::vector::normalize(&v).unwrap()[0];
            all.push((key, score));
        }
    }
    all.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    for k in [1, 5, 17, 80, 100] {
        let hits = s.search(&X, k).unwrap();
        assert!(
            hits.iter()
                .map(|h| &h.document.0)
                .eq(all.iter().take(k).map(|row| &row.0))
        );
    }
}

#[test]
fn revision_ceiling_and_failed_revival_preserve_tombstones() {
    let mut s = store("ceiling");
    s.remove(id("a"), u64::MAX - 1).unwrap();
    assert!(s.upsert(id("a"), u64::MAX, "invalid", &[0., 0.]).is_err());
    assert_eq!(s.upsert(id("a"), 1, "old", &X), Err(StoreError::Stale));
    assert!(s.search(&X, usize::MAX).unwrap().is_empty());
    s.upsert(id("a"), u64::MAX, "valid", &X).unwrap();
    assert_eq!(s.remove(id("a"), u64::MAX), Err(StoreError::Conflict));
    assert_eq!(s.search(&X, 1).unwrap()[0].revision, u64::MAX);
}

#[test]
fn bulk_replacements_and_deletions_filter_before_top_k() {
    let mut s = store("bulk");
    for i in 0..10_000 {
        let key = format!("{i:05}");
        s.upsert(id(&key), 1, "old", &X).unwrap();
        if i % 2 == 0 {
            s.remove(id(&key), 2).unwrap();
        } else {
            s.upsert(id(&key), 2, "active", &Y).unwrap();
        }
    }
    let hits = s.search(&X, usize::MAX).unwrap();
    assert_eq!(hits.len(), 5000);
    for (i, h) in hits.iter().enumerate() {
        assert_eq!(h.document.0, format!("{:05}", 2 * i + 1));
        assert_eq!((h.score, h.revision), (0., 2));
    }
}

#[test]
fn batched_scores_match_checked_scalar_bits_at_every_tail_length() {
    for dim in [1, 3, 8, 383, 384, 385] {
        let mut s = VectorStore::new(WorkspaceId("test".into()), dim).unwrap();
        let query: Vec<f32> = (0..dim).map(|j| (j % 7) as f32 - 3.).collect();
        let q = normalize(&query).unwrap();
        let mut expected = Vec::new();
        for i in 0..=18 {
            let key = format!("{i:02}");
            if i == 6 {
                s.remove(id(&key), 1).unwrap();
                continue;
            }
            let mut values: Vec<f32> = (0..dim)
                .map(|j| ((i * 13 + j * 7) % 29) as f32 - 14.5)
                .collect();
            match i {
                0 => values.fill(f32::MAX),
                1 => values.fill(f32::from_bits(1)),
                8 | 17 => values.clone_from(&query),
                _ => {}
            }
            s.upsert(id(&key), 1, "test", &values).unwrap();
            let score = dot_product(&normalize(&values).unwrap(), &q)
                .unwrap()
                .clamp(-1., 1.);
            expected.push((key, score));
            expected.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            for k in [1, 5, usize::MAX] {
                let hits = s.search(&query, k).unwrap();
                assert_eq!(hits.len(), expected.len().min(k));
                for (hit, (key, score)) in hits.iter().zip(&expected) {
                    assert_eq!(&hit.document.0, key);
                    assert_eq!(hit.score.to_bits(), score.to_bits());
                }
            }
        }
    }
}
