use super::*;
use std::{
    fs,
    path::{Path, PathBuf},
};
fn open(root: &Path, name: String, uk: bool) -> Result<Arc<Workspace>, StoreError> {
    open_workspace(root.to_string_lossy().into(), name, config(uk, "INV-"))
}
fn config(ukrainian: bool, prefix: &str) -> Config {
    Config {
        ukrainian,
        pattern: Pattern {
            prefix: prefix.into(),
            alphanumeric: false,
        },
        embedding: None,
        gate: None,
    }
}
fn batch(row: Row) -> Change {
    Change {
        row: row.into(),
        effective_from: None,
    }
}
impl Workspace {
    fn write(&self, row: Row) -> Result<(), StoreError> {
        self.apply(vec![batch(row)], false)
    }
    fn read_row(&self, id: &str) -> Result<Option<Row>, StoreError> {
        Ok(self.read(id.into(), None)?.map(Into::into))
    }
    fn search(
        &self,
        text: &str,
        code: Option<&str>,
        limit: u32,
    ) -> Result<Vec<Citation>, StoreError> {
        match self.query(Query {
            text: text.into(),
            code: code.map(Into::into),
            limit,
            ..Default::default()
        })? {
            Answer::Candidates { hits, .. } => Ok(hits),
            Answer::InsufficientEvidence { .. } => Ok(vec![]),
            _ => panic!("keyword matches are never supported"),
        }
    }
}

struct Temp(PathBuf);
impl Temp {
    fn new(tag: &str) -> Self {
        Self(std::env::temp_dir().join(format!(
                    "evidence-{tag}-{}-{}",
                    std::process::id(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_nanos()
                )))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn row(revision: u64, text: &str) -> Row {
    Row {
        id: "terms".into(),
        revision,
        section: Some(LegacySection {
            text: text.into(),
            anchor: "p2".into(),
            code: "INV-418".into(),
        }),
    }
}
#[test]
fn partial_staging_file_does_not_replace_committed_row() {
    let root = Temp::new("staging");
    let dir = root.0.join("evidence-v1/686f74656c");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("7465726d73.json"),
        serde_json::to_vec(&row(1, "original")).unwrap(),
    )
    .unwrap();
    fs::write(dir.join("pending"), b"{").unwrap();
    let reopened = open(&root.0, "hotel".into(), false).unwrap();
    assert_eq!(reopened.read_row("terms").unwrap().unwrap().revision, 1);
    reopened.write(row(2, "replacement")).unwrap();
    assert_eq!(reopened.read_row("terms").unwrap().unwrap().revision, 2);
}

#[test]
fn durable_revisions_and_locks() {
    let root = Temp::new("durable");
    let open = || self::open(&root.0, "../hotel".into(), false);
    let ws = open().unwrap();
    assert!(matches!(open(), Err(StoreError::Busy)));
    ws.write(row(1, "30 days")).unwrap();
    ws.write(row(1, "30 days")).unwrap();
    assert_eq!(
        ws.write(row(1, "90 days")),
        Err(StoreError::Conflict { index: 0 })
    );
    assert_eq!(
        ws.write(row(2, " ")),
        Err(StoreError::InvalidDocument { index: Some(0) })
    );
    ws.write(row(2, "14 днів")).unwrap();
    drop(ws);
    let ws = open().unwrap();
    assert_eq!(ws.search("30", None, 1).unwrap(), Vec::<Citation>::new());
    let hit = &ws.search("днів", Some("INV-418"), 1).unwrap()[0];
    assert_eq!(hit.end as usize, "14 днів".len());
    assert_eq!(hit.quote, "14 днів");
    let mut deleted = row(3, "");
    deleted.section = None;
    ws.write(deleted).unwrap();
    drop(ws);
    let ws = open().unwrap();
    assert_eq!(
        ws.write(row(2, "14 днів")),
        Err(StoreError::Stale { index: 0 })
    );
    assert_eq!(
        ws.search("", Some("INV-418"), 1).unwrap(),
        Vec::<Citation>::new()
    );
    assert_eq!(ws.search("x", None, 26), Err(StoreError::InvalidQuery));
}
#[test]
fn large_revision_reopens_and_restores_after_deletion() {
    let root = Temp::new("large");
    let ws = open(&root.0, "test".into(), false).unwrap();
    ws.write(row(1, "original")).unwrap();
    let large = "word ".repeat(3200);
    ws.write(row(2, &large)).unwrap();
    drop(ws);
    let ws = open(&root.0, "test".into(), false).unwrap();
    assert_eq!(ws.read_row("terms").unwrap(), Some(row(2, &large)));
    ws.write(Row {
        id: "terms".into(),
        revision: 3,
        section: None,
    })
    .unwrap();
    assert!(ws.read_row("terms").unwrap().unwrap().section.is_none());
    ws.write(row(4, "restored")).unwrap();
    assert_eq!(ws.read_row("terms").unwrap(), Some(row(4, "restored")));
}
#[test]
fn unicode_matching_keeps_byte_ranges_and_exact_metadata() {
    let root = Temp::new("unicode");
    let ws = open(&root.0, "test".into(), true).unwrap();
    let text = "Краи\u{306} 3 дні";
    ws.write(row(1, text)).unwrap();
    let result = ws.search("край днів", Some("INV-418"), 1).unwrap();
    assert_eq!(result[0].quote, text);
    assert_eq!(result[0].end as usize, text.len());
    assert_eq!(
        ws.search("край", Some("INV-４１８"), 1).unwrap(),
        Vec::<Citation>::new()
    );
}
#[test]
fn failed_write_and_corrupt_file() {
    let root = Temp::new("io");
    let ws = open(&root.0, "a".into(), false).unwrap();
    ws.write(row(1, "original")).unwrap();
    let path = root.0.join("evidence-v2/61.sqlite");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("CREATE TRIGGER fail BEFORE INSERT ON revisions BEGIN SELECT RAISE(ABORT,'write failure'); END;").unwrap();
    drop(db);
    assert_eq!(ws.write(row(2, "changed")), Err(StoreError::Io));
    assert_eq!(ws.search("original", None, 1).unwrap()[0].revision, 1);
    drop(ws);
    fs::write(path, b"{").unwrap();
    assert!(matches!(
        open(&root.0, "a".into(), false),
        Err(StoreError::Corrupt)
    ));
}

#[cfg(all(test, any(target_os = "android", target_os = "linux")))]
#[test]
#[ignore = "writes 10k synthetic sections and samples Linux process RSS"]
fn memory_profile() {
    fn sample(stage: &str) {
        let status = fs::read_to_string("/proc/self/status").unwrap();
        let kib = |key: &str| {
            status
                .lines()
                .find(|line| line.starts_with(key))
                .unwrap()
                .split_whitespace()
                .nth(1)
                .unwrap()
        };
        println!(
            "{stage} rss_kib={} peak_kib={}",
            kib("VmRSS:"),
            kib("VmHWM:")
        );
    }
    let tmp = Temp::new("memory");
    let open = || self::open(&tmp.0, "profile".into(), false).unwrap();
    let mut ws = open();
    sample("empty");
    let text = "Payment is due in 14 days from receipt of this invoice please include the reference number and contact the supplier for delivery details";
    for i in 0..10000 {
        let row = Row {
            id: format!("document-{i:032}"),
            revision: 1,
            section: Some(LegacySection {
                text: text.into(),
                anchor: "terms".into(),
                code: format!("INV-{i}"),
            }),
        };
        ws.write(row).unwrap();
    }
    drop(ws);
    for pass in 1..=3 {
        ws = open();
        sample(&format!("open-{pass}"));
        for _ in 0..50 {
            assert_eq!(ws.search("payment", None, 5).unwrap().len(), 5);
        }
        sample("searched");
        if pass == 3 {
            for i in 0..10000 {
                ws.write(Row {
                    id: format!("document-{i:032}"),
                    revision: 2,
                    section: None,
                })
                .unwrap();
            }
            assert_eq!(
                ws.search("payment", None, 1).unwrap(),
                Vec::<Citation>::new()
            );
            sample("removed");
        }
        drop(ws);
        sample("closed");
    }
}

#[test]
fn legacy_code_omissions_are_visible_to_the_current_handle() {
    let root = Temp::new("migration-count");
    let dir = root.0.join("evidence-v1/61");
    fs::create_dir_all(&dir).unwrap();
    let mut document = row(1, "original");
    document.section.as_mut().unwrap().code = "PO-7".into();
    fs::write(
        dir.join("7465726d73.json"),
        serde_json::to_vec(&document).unwrap(),
    )
    .unwrap();
    for _ in 0..2 {
        let db = open(&root.0, "a".into(), false).unwrap();
        assert_eq!(db.migration_skipped_codes(), Ok(1));
        let s = db
            .read("terms".into(), None)
            .unwrap()
            .unwrap()
            .section
            .unwrap();
        assert_eq!(s.code, "");
        assert_eq!(s.text, "original");
    }
}
#[test]
fn change_pattern_and_close() {
    let root = Temp::new("pattern");
    let db = open(&root.0, "shop".into(), false).unwrap();
    assert_eq!(db.read("terms".into(), None), Ok(None));
    db.write(row(1, "Due")).unwrap();
    let pattern = |prefix: &str| Pattern {
        prefix: prefix.into(),
        alphanumeric: true,
    };
    assert_eq!(
        db.change_code_pattern(pattern("")),
        Err(StoreError::InvalidCodePrefix)
    );
    assert_eq!(db.change_code_pattern(pattern("PO-")), Ok(1));
    assert!(db.write(row(2, "Due")).is_err());
    let mut po = row(2, "Due");
    po.section.as_mut().unwrap().code = "PO-A7".into();
    db.write(po).unwrap();
    db.shutdown().unwrap();
    db.shutdown().unwrap();
    assert_eq!(db.read("terms".into(), None), Err(StoreError::Closed));
    assert!(matches!(
        open(&root.0, "shop".into(), false),
        Err(StoreError::ConfigMismatch)
    ));
    let db = open_workspace(
        root.0.to_string_lossy().into(),
        "shop".into(),
        Config {
            pattern: pattern("PO-"),
            ..config(false, "INV-")
        },
    )
    .unwrap();
    let Answer::Supported { hits, .. } = db
        .query(Query {
            text: "When is PO-A7 due?".into(),
            limit: 1,
            exact: true,
            ..Default::default()
        })
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(hits[0].code, "PO-A7");
}
#[test]
fn atomic_batches_and_dates() {
    let root = Temp::new("batch");
    let db = open(&root.0, "shop".into(), false).unwrap();
    assert_eq!(
        db.apply((0..101).map(|_| batch(row(1, "early"))).collect(), false),
        Err(StoreError::InvalidRequest)
    );
    assert_eq!(
        db.apply(vec![batch(row(1, "early")), batch(row(1, "late"))], false),
        Err(StoreError::Conflict { index: 1 })
    );
    assert_eq!(db.read("terms".into(), None), Ok(None));
    let dated = |date: &str| Change {
        effective_from: Some(date.into()),
        ..batch(row(2, "late"))
    };
    assert_eq!(
        db.apply(vec![batch(row(1, "early")), dated("2025-02-29")], false),
        Err(StoreError::InvalidDocument { index: Some(1) })
    );
    assert_eq!(db.read("terms".into(), None), Ok(None));
    db.apply(vec![batch(row(1, "early")), dated("2025-03-01")], false)
        .unwrap();
    for text in ["late", "", "INV-418"] {
        let query = |date: &str| {
            db.query(Query {
                text: text.into(),
                exact: text == "INV-418",
                code: text.is_empty().then(|| "INV-418".into()),
                limit: 1,
                as_of: Some(date.into()),
            })
        };
        assert_eq!(query("bad"), Err(StoreError::InvalidQuery));
        let (Answer::Supported { hits, .. } | Answer::Candidates { hits, .. }) =
            query("2025-03-01").unwrap()
        else {
            panic!()
        };
        assert_eq!(hits[0].quote, "late");
    }
    assert!(db.search("late", None, 1).unwrap().is_empty());
    assert_eq!(db.verify(1, vec![]), Err(StoreError::Closed));
}
#[test]
fn native_invoice_fixture() {
    let root = Temp::new("fixture");
    let cases: serde_json::Value =
        serde_json::from_str(include_str!("../../../../../fixtures/cases.json")).unwrap();
    let mut checked = 0;
    let mut current = None;
    let mut name = "";
    for step in cases["steps"].as_array().unwrap() {
        let op = step["op"].as_str().unwrap();
        if step["workspace"] != name || op == "reopen" {
            drop(current.take());
            name = step["workspace"].as_str().unwrap();
            current = Some(open(&root.0, name.into(), false).unwrap());
        }
        let db = current.as_ref().unwrap();
        match op {
            "reopen" => {}
            "upsert" | "remove" => db
                .write(Row {
                    id: step["id"].as_str().unwrap().into(),
                    revision: step["revision"].as_u64().unwrap(),
                    section: (op == "upsert").then(|| LegacySection {
                        text: step["quote"].as_str().unwrap().into(),
                        code: step["code"].as_str().unwrap().into(),
                        anchor: "p1".into(),
                    }),
                })
                .unwrap(),
            "ask" | "search" => {
                let result = db
                    .query(Query {
                        text: step["query"].as_str().unwrap().into(),
                        limit: 1,
                        exact: true,
                        ..Default::default()
                    })
                    .unwrap();
                if step["expected"] == "insufficient_evidence" {
                    assert!(matches!(result, Answer::InsufficientEvidence { .. }))
                } else {
                    let Answer::Supported { hits, .. } = result else {
                        panic!()
                    };
                    assert_eq!(hits.len(), 1);
                    let hit = &hits[0];
                    assert_eq!(hit.workspace, name);
                    assert_eq!(
                        serde_json::json!([hit.id, hit.revision, hit.quote]),
                        step["expected"]
                    );
                }
                checked += 1;
            }
            _ => panic!(),
        }
    }
    assert_eq!(checked, 7);
}

#[test]
fn last_stale_change_rolls_back_the_previous_99() {
    let root = Temp::new("batch-limit");
    let db = open(&root.0, "shop".into(), false).unwrap();
    db.write(row(2, "committed")).unwrap();
    let mut changes = (0..99)
        .map(|i| {
            let mut document = row(1, "pending");
            document.id = format!("other-{i}");
            batch(document)
        })
        .collect::<Vec<_>>();
    changes.push(batch(row(1, "stale")));
    assert_eq!(
        db.apply(changes, false),
        Err(StoreError::Stale { index: 99 })
    );
    assert!(db.search("pending", None, 25).unwrap().is_empty());
    assert_eq!(db.read_row("terms").unwrap(), Some(row(2, "committed")));
}

#[test]
fn dated_deletion_hides_both_exact_and_keyword_matches() {
    let root = Temp::new("dated-delete");
    let db = open(&root.0, "shop".into(), false).unwrap();
    let deletion = Change {
        row: StoredRow {
            id: "terms".into(),
            revision: 2,
            section: None,
        },
        effective_from: Some("2025-02-01".into()),
    };
    db.apply(vec![batch(row(1, "Due")), deletion], false)
        .unwrap();
    for exact in [false, true] {
        let search = |date: &str| {
            db.query(Query {
                text: if exact { "INV-418" } else { "Due" }.into(),
                limit: 1,
                exact,
                as_of: Some(date.into()),
                ..Default::default()
            })
            .unwrap()
        };
        let found = search("2025-01-31");
        assert_eq!(matches!(found, Answer::Supported { .. }), exact);
        assert_eq!(matches!(found, Answer::Candidates { .. }), !exact);
        assert!(matches!(
            search("2025-02-01"),
            Answer::InsufficientEvidence { .. }
        ));
    }
}

#[test]
fn reads_follow_the_date_and_refusals_report_only_known_counts() {
    let root = Temp::new("dated-read");
    let db = open(&root.0, "shop".into(), false).unwrap();
    let mut other = row(1, "Old");
    other.id = "moved".into();
    other.section.as_mut().unwrap().code = "INV-9".into();
    let mut recoded = row(2, "New");
    recoded.id = "moved".into();
    recoded.section.as_mut().unwrap().code = "INV-10".into();
    db.apply(
        vec![
            Change {
                effective_from: Some("2027-01-01".into()),
                ..batch(row(1, "scheduled"))
            },
            batch(other),
            batch(recoded),
        ],
        false,
    )
    .unwrap();
    let read = |date: Option<&str>| db.read("terms".into(), date.map(Into::into));
    assert_eq!(read(None), Ok(None));
    assert_eq!(read(Some("2026-12-31")), Ok(None));
    for date in ["2027-01-01", "2027-06-01"] {
        assert_eq!(read(Some(date)).unwrap().unwrap().revision, 1);
    }
    assert_eq!(read(Some("2027-02-30")), Err(StoreError::InvalidQuery));

    let mut gone = row(2, "");
    gone.section = None;
    assert_eq!(
        db.apply(
            vec![Change {
                row: StoredRow {
                    id: "terms".into(),
                    revision: 2,
                    section: None
                },
                effective_from: None
            }],
            false
        ),
        Err(StoreError::ScheduledConflict { index: 0 })
    );
    db.apply(vec![batch(gone)], true).unwrap();
    let mut twin = row(1, "Twin");
    twin.id = "twin".into();
    twin.section.as_mut().unwrap().code = "INV-10".into();
    db.write(twin).unwrap();
    let ask = |text: &str, exact| {
        db.query(Query {
            text: text.into(),
            limit: 1,
            exact,
            as_of: Some("2027-06-01".into()),
            ..Default::default()
        })
        .unwrap()
    };
    let counts = |deleted, superseded, ambiguous| Answer::InsufficientEvidence {
        excluded_deleted: deleted,
        excluded_superseded: superseded,
        ambiguous,
    };
    assert_eq!(ask("INV-418", true), counts(Some(1), Some(0), Some(0)));
    assert_eq!(ask("INV-9", true), counts(Some(0), Some(1), Some(0)));
    assert_eq!(ask("INV-10", true), counts(Some(0), Some(0), Some(2)));
    // Keyword search does not count exclusions, so it must not claim zero.
    assert_eq!(ask("scheduled", false), counts(None, None, None));

    assert_eq!(db.compact("soon".into()), Err(StoreError::InvalidQuery));
    assert_eq!(db.compact("2027-06-01".into()), Ok(2));
    assert_eq!(read(Some("2027-01-01")), Err(StoreError::HistoryCompacted));
    assert_eq!(db.delete_v1_archive(), Ok(false));
}

#[test]
fn vectors_round_trip_through_mobile_records() {
    let root = Temp::new("mobile-vectors");
    let db = open_workspace(
        root.0.to_string_lossy().into(),
        "hotel".into(),
        Config {
            embedding: Some(Embedding {
                model: "fixture".into(),
                dimension: 2,
            }),
            ..config(false, "INV-")
        },
    )
    .unwrap();
    db.write(row(1, "payment due")).unwrap();
    let mut batch = db.missing_vectors(1, None).unwrap();
    assert_eq!(batch[0].quote, "payment due");
    batch[0].vector = vec![0., 1.];
    assert_eq!(
        db.missing_vectors(1, Some("2026-13-01".into())).err(),
        Some(StoreError::InvalidQuery)
    );
    let unknown = VectorChunk {
        id: "unknown".into(),
        revision: 1,
        anchor: "p2".into(),
        start: 0,
        end: 1,
        quote: String::new(),
        vector: vec![0., 1.],
    };
    assert_eq!(
        db.set_vectors(vec![unknown]),
        Err(StoreError::InvalidDocument { index: Some(0) })
    );
    db.set_vectors(batch).unwrap();
    assert!(db.missing_vectors(1, None).unwrap().is_empty());
    let Answer::Candidates { hits, .. } = db
        .hybrid(
            Query {
                text: "payment unrelated".into(),
                limit: 5,
                ..Default::default()
            },
            Some(vec![0., 1.]),
            false,
        )
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(
        (hits[0].keyword_rank, hits[0].semantic_rank),
        (Some(1), Some(1))
    );
}

#[test]
fn lookup_code_never_falls_through_to_candidates() {
    let root = Temp::new("literal");
    let db = open(&root.0, "hotel".into(), false).unwrap();
    db.write(row(1, "payment due")).unwrap();
    let query = |text: &str| Query {
        text: text.into(),
        exact: true,
        limit: 1,
        ..Default::default()
    };
    assert!(matches!(
        db.hybrid(
            Query {
                exact: false,
                ..query("payment")
            },
            None,
            false
        ),
        Ok(Answer::Candidates { .. })
    ));
    let refused = |ambiguous| Answer::InsufficientEvidence {
        excluded_deleted: Some(0),
        excluded_superseded: Some(0),
        ambiguous: Some(ambiguous),
    };
    assert_eq!(db.query(query("payment")), Ok(refused(0)));
    assert!(matches!(
        db.query(query("INV-418")),
        Ok(Answer::Supported { .. })
    ));
    let mut second = row(1, "payment");
    second.id = "second".into();
    db.write(second).unwrap();
    assert_eq!(db.query(query("payment INV-418")), Ok(refused(2)));
}

#[test]
fn only_exact_codes_and_accepted_scores_are_supported() {
    let root = Temp::new("supported");
    let gated = |threshold| Config {
        gate: Some(Gate {
            reranker: "fixture".into(),
            margin: false,
            threshold,
        }),
        ..config(false, "INV-")
    };
    let path = root.0.to_string_lossy().into_owned();
    let db = open_workspace(path.clone(), "hotel".into(), gated(0.5)).unwrap();
    db.write(row(1, "payment due INV-418")).unwrap();
    let ask = |text: &str, code: Option<&str>, exact| Query {
        text: text.into(),
        code: code.map(Into::into),
        limit: 5,
        exact,
        ..Default::default()
    };
    let unverified = [
        db.query(ask("payment", None, false)),
        db.query(ask("payment", Some("INV-418"), false)),
        db.query(ask("", Some("INV-418"), false)),
        db.query(ask("INV-418", None, false)),
        db.hybrid(ask("payment", None, false), None, false),
    ];
    for answer in unverified {
        let Ok(Answer::Candidates { query_id, hits }) = answer else {
            panic!("{answer:?}")
        };
        assert_eq!((hits.len(), hits[0].code.as_str()), (1, "INV-418"));
        let verified = db.verify(query_id, vec![0.75]).unwrap();
        let Answer::Supported {
            hits: cited,
            reason: Reason::Verified,
        } = verified
        else {
            panic!("{verified:?}")
        };
        assert_eq!(cited, hits);
        assert_eq!(db.verify(query_id, vec![0.25]), Ok(insufficient()));
        assert_eq!(db.verify(query_id, vec![]), Err(StoreError::InvalidQuery));
    }
    for answer in [
        db.query(ask("INV-418", None, true)),
        db.hybrid(ask("INV-418", None, false), None, false),
    ] {
        assert!(
            matches!(
                answer,
                Ok(Answer::Supported {
                    reason: Reason::ExactCode,
                    ..
                })
            ),
            "{answer:?}"
        );
    }
    // Nothing counted the excluded sources here, so do not claim there were none.
    assert_eq!(
        db.hybrid(ask("absent", None, false), None, false),
        Ok(insufficient())
    );
    drop(db);
    assert_eq!(
        open_workspace(path, "hotel".into(), gated(0.25)).err(),
        Some(StoreError::ConfigMismatch)
    );
}
