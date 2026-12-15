//! One active workspace per module. Only the native wrapper supplies the storage root.
use evidence_core::lexical::{LexicalIndex, ukrainian_terms};
use evidence_core::{
    evidence::{Candidate, Outcome, Snapshot},
    store::{DocumentId, WorkspaceId},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

type Reply = Result<Value, &'static str>;
const INDEX_LIMIT: usize = 64 * 1024 * 1024;
const MAX_REVISION: u64 = 9_007_199_254_740_991;

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Section {
    text: String,
    anchor: String,
    code: String,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Row {
    id: String,
    revision: u64,
    section: Option<Section>,
}

fn valid(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.contains('\0')
}
fn key(s: &str) -> String {
    use std::fmt::Write;
    let mut name = String::new();
    for byte in s.bytes() {
        write!(name, "{byte:02x}").unwrap();
    }
    name
}
impl Row {
    fn valid(&self) -> bool {
        valid(&self.id, 96)
            && self.revision <= MAX_REVISION
            && self.section.as_ref().is_none_or(|s| {
                valid(&s.text, 16384)
                    && valid(&s.anchor, 128)
                    && (s.code.is_empty() || (valid(&s.code, 128) && s.code.trim() == s.code))
            })
    }
    // Row metadata, duplicated map keys, text and optional exact-code posting.
    fn units(&self) -> usize {
        512 + 2 * self.id.len()
            + self.section.as_ref().map_or(0, |s| {
                512 + s.text.len() * 2 + s.anchor.len() + s.code.len() * 2
            })
    }
    fn terms(&self) -> Option<(&str, &str)> {
        self.section
            .as_ref()
            .map(|s| (s.text.as_str(), s.code.as_str()))
    }
}

struct Workspace {
    name: String,
    dir: PathBuf,
    _lock: File,
    rows: BTreeMap<String, Row>,
    index: LexicalIndex,
    row_units: usize,
    budget: usize,
}

impl Workspace {
    #[cfg(test)]
    fn open(root: &Path, name: String) -> Result<Self, &'static str> {
        Self::open_with(root, name, false, INDEX_LIMIT)
    }
    fn open_with(
        root: &Path,
        name: String,
        ukrainian: bool,
        budget: usize,
    ) -> Result<Self, &'static str> {
        if !valid(&name, 96) {
            return Err("INVALID_WORKSPACE");
        }
        let dir = root.join("evidence-v1").join(key(&name));
        fs::create_dir_all(&dir).map_err(|_| "IO")?;
        let lock = File::create(dir.join("writer")).map_err(|_| "IO")?;
        lock.try_lock().map_err(|_| "BUSY")?;
        let mut ws = Self {
            name,
            dir,
            _lock: lock,
            rows: BTreeMap::new(),
            index: if ukrainian {
                LexicalIndex::with_analyzer(ukrainian_terms)
            } else {
                LexicalIndex::default()
            },
            row_units: 0,
            budget,
        };
        for entry in fs::read_dir(&ws.dir).map_err(|_| "IO")? {
            let path = entry.map_err(|_| "IO")?.path();
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            if fs::metadata(&path).map_err(|_| "IO")?.len() > 110000 {
                return Err("CORRUPT");
            }
            let row: Row = serde_json::from_slice(&fs::read(&path).map_err(|_| "IO")?)
                .map_err(|_| "CORRUPT")?;
            if !row.valid() || path != ws.path(&row.id) {
                return Err("CORRUPT");
            }
            ws.check_budget(&row)?;
            ws.install(row);
        }
        Ok(ws)
    }
    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(key(id) + ".json")
    }
    fn next_row_units(&self, row: &Row) -> usize {
        self.row_units - self.rows.get(&row.id).map_or(0, Row::units) + row.units()
    }
    fn check_budget(&self, row: &Row) -> Result<(), &'static str> {
        let index_units = self
            .index
            .projected_units(self.rows.get(&row.id).and_then(Row::terms), row.terms());
        if self.next_row_units(row).saturating_add(index_units) > self.budget {
            return Err("INDEX_LIMIT");
        }
        Ok(())
    }
    fn install(&mut self, row: Row) {
        self.row_units = self.next_row_units(&row);
        self.index.replace(
            &row.id,
            self.rows.get(&row.id).and_then(Row::terms),
            row.terms(),
        );
        self.rows.insert(row.id.clone(), row);
    }
    fn write(&mut self, row: Row) -> Reply {
        if !row.valid() {
            return Err("INVALID_DOCUMENT");
        }
        if let Some(old) = self.rows.get(&row.id) {
            if old.revision > row.revision {
                return Err("STALE");
            }
            if old.revision == row.revision {
                return if old == &row {
                    Ok(Value::Null)
                } else {
                    Err("CONFLICT")
                };
            }
        }
        self.check_budget(&row)?;
        // Never expose partial writes. A failed operation leaves postings untouched.
        let tmp = self.dir.join("pending");
        let mut file = File::create(&tmp).map_err(|_| "IO")?;
        let data = serde_json::to_vec(&row).map_err(|_| "IO")?;
        file.write_all(&data)
            .and_then(|_| file.sync_all())
            .map_err(|_| "IO")?;
        fs::rename(tmp, self.path(&row.id)).map_err(|_| "IO")?;
        self.install(row);
        Ok(Value::Null)
    }
    fn search(&self, query: &str, code: Option<&str>, limit: usize) -> Reply {
        if !(1..=25).contains(&limit)
            || query.len() > 1024
            || query.contains('\0')
            || code.is_some_and(|s| !valid(s, 128) || s.trim() != s)
        {
            return Err("INVALID_QUERY");
        }
        self.citations(self.index.search(query, code, limit))
    }
    fn invoice(&self, query: &str) -> Reply {
        if query.len() > 1024 || query.contains('\0') {
            return Err("INVALID_QUERY");
        }
        self.citations(self.index.invoice(query))
    }
    fn citations<'a>(&self, ids: impl IntoIterator<Item = &'a str>) -> Reply {
        let hits: Vec<_> = ids
            .into_iter()
            .map(|id| {
                let row = &self.rows[id];
                let s = row
                    .section
                    .as_ref()
                    .expect("only active sections are indexed");
                json!({"workspace":self.name,"id":id,"revision":row.revision,"anchor":s.anchor,
                "code":s.code,"quote":s.text,"start":0,"end":s.text.len()})
            })
            .collect();
        Ok(
            json!({"status":if hits.is_empty(){"insufficient_evidence"}else{"supported"},"hits":hits}),
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Score {
    workspace: String,
    id: String,
    revision: u64,
    score: f64,
}

fn rank(
    workspace: String,
    active: &[Row],
    keyword: &[Score],
    semantic: Option<&[Score]>,
    limit: usize,
) -> Reply {
    if !valid(&workspace, 96)
        || !(1..=25).contains(&limit)
        || active.len() > 64
        || keyword.len() > 128
        || semantic.is_some_and(|s| s.len() > 128)
    {
        return Err("INVALID_REQUEST");
    }
    let mut snapshot = Snapshot::new(WorkspaceId(workspace), 1).map_err(|_| "INVALID_REQUEST")?;
    let mut codes = BTreeMap::new();
    for row in active {
        if !row.valid() {
            return Err("INVALID_DOCUMENT");
        }
        let section = row.section.as_ref().ok_or("INVALID_DOCUMENT")?;
        snapshot
            .add_section(
                DocumentId(row.id.clone()),
                row.revision,
                &section.anchor,
                &section.text,
                &section.code,
            )
            .map_err(|_| "INVALID_DOCUMENT")?;
        codes.insert(row.id.as_str(), section.code.as_str());
    }
    fn candidates(scores: &[Score]) -> Vec<Candidate<'_>> {
        scores
            .iter()
            .map(|s| Candidate {
                workspace: &s.workspace,
                document: &s.id,
                revision: s.revision,
                chunk: 0,
                score: s.score,
            })
            .collect()
    }
    let keyword = candidates(keyword);
    let result = match semantic {
        Some(scores) => snapshot.fuse(&keyword, &candidates(scores), &[], limit),
        None => snapshot.rank(&keyword, limit),
    }
    .map_err(|_| "INVALID_REQUEST")?;
    let Outcome::Supported(hits) = result else {
        return Ok(json!({"status":"insufficient_evidence","hits":[]}));
    };
    let hits:Vec<_>=hits.into_iter().map(|h|json!({
        "workspace":h.source.workspace,"id":h.source.document,"revision":h.source.revision,
        "code":codes[h.source.document],"anchor":h.anchor,"quote":h.quote,
        "start":h.range.start,"end":h.range.end,"score":h.source.score,
        "keywordRank":h.fusion.and_then(|t|t.keyword_rank),"semanticRank":h.fusion.and_then(|t|t.semantic_rank)
    })).collect();
    Ok(json!({"status":"supported","hits":hits}))
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Request {
    Rank {
        workspace: String,
        active: Vec<Row>,
        keyword: Vec<Score>,
        semantic: Option<Vec<Score>>,
        limit: usize,
    },
    Read {
        handle: u64,
        id: String,
    },
    Open {
        workspace: String,
        #[serde(default)]
        ukrainian: bool,
    },
    Close {
        handle: u64,
    },
    Upsert {
        handle: u64,
        id: String,
        revision: u64,
        section: Section,
    },
    Remove {
        handle: u64,
        id: String,
        revision: u64,
    },
    Invoice {
        handle: u64,
        query: String,
    },
    Search {
        handle: u64,
        query: String,
        code: Option<String>,
        limit: usize,
    },
}

#[derive(Default)]
struct State {
    generation: u64,
    active: Option<Workspace>,
}
impl State {
    fn apply(&mut self, root: &Path, request: Request) -> Reply {
        let token = match &request {
            Request::Open { .. } | Request::Rank { .. } => None,
            Request::Read { handle, .. }
            | Request::Close { handle }
            | Request::Invoice { handle, .. }
            | Request::Search { handle, .. }
            | Request::Remove { handle, .. }
            | Request::Upsert { handle, .. } => Some(*handle),
        };
        if token.is_some_and(|h| h != self.generation || self.active.is_none()) {
            return Err("CLOSED");
        }
        match request {
            Request::Rank {
                workspace,
                active,
                keyword,
                semantic,
                limit,
            } => rank(workspace, &active, &keyword, semantic.as_deref(), limit),
            Request::Read { id, .. } => {
                if !valid(&id, 96) {
                    return Err("INVALID_DOCUMENT");
                }
                Ok(json!(self.active.as_ref().ok_or("CLOSED")?.rows.get(&id)))
            }
            Request::Open {
                workspace,
                ukrainian,
            } => {
                self.active = None;
                self.generation += 1;
                self.active = Some(Workspace::open_with(
                    root,
                    workspace,
                    ukrainian,
                    INDEX_LIMIT,
                )?);
                Ok(json!(self.generation))
            }
            Request::Close { .. } => {
                self.active = None;
                Ok(Value::Null)
            }
            Request::Upsert {
                id,
                revision,
                section,
                ..
            } => self.active.as_mut().ok_or("CLOSED")?.write(Row {
                id,
                revision,
                section: Some(section),
            }),
            Request::Remove { id, revision, .. } => {
                self.active.as_mut().ok_or("CLOSED")?.write(Row {
                    id,
                    revision,
                    section: None,
                })
            }
            Request::Invoice { query, .. } => self.active.as_ref().ok_or("CLOSED")?.invoice(&query),
            Request::Search {
                query, code, limit, ..
            } => self
                .active
                .as_ref()
                .ok_or("CLOSED")?
                .search(&query, code.as_deref(), limit),
        }
    }
}

#[derive(Default, uniffi::Object)]
pub struct SearchSession(Mutex<State>);

#[uniffi::export]
impl SearchSession {
    #[uniffi::constructor]
    pub fn new() -> Self {
        Self::default()
    }
    pub fn execute(&self, root: String, request: String) -> String {
        if request.len() > 512 * 1024 {
            return json!({"error":"INVALID_REQUEST"}).to_string();
        }
        let result = serde_json::from_str(&request)
            .map_err(|_| "INVALID_REQUEST")
            .and_then(|req| {
                self.0
                    .lock()
                    .map_err(|_| "UNAVAILABLE")?
                    .apply(Path::new(&root), req)
            });
        match result {
            Ok(value) => json!({"value":value}),
            Err(error) => json!({"error":error}),
        }
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) struct Temp(pub(super) PathBuf);
    impl Temp {
        pub(super) fn new(tag: &str) -> Self {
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
            section: Some(Section {
                text: text.into(),
                anchor: "p2".into(),
                code: "INV-418".into(),
            }),
        }
    }
    #[test]
    fn host_rank_is_scoped_deduplicated_and_preserves_bytes() {
        let session = SearchSession::new();
        let send = |req: &Value| {
            serde_json::from_str::<Value>(&session.execute(String::new(), req.to_string())).unwrap()
        };
        let score = |ws: &str, rev: u64, n: u32| json!({"workspace":ws,"id":"terms","revision":rev,"score":n});
        let mut req = json!({"op":"rank","workspace":"hotel","active":[row(2,"Київ")],"keyword":[score("other",2,99),score("hotel",1,88),score("hotel",2,1),score("hotel",2,3)],"limit":1});
        let reply = send(&req);
        let hit = &reply["value"]["hits"][0];
        assert_eq!(hit["score"], 3.0);
        assert_eq!(hit["end"], 8);
        assert_eq!(hit["anchor"], "p2");
        req["semantic"] = json!([score("hotel", 2, 5)]);
        assert_eq!(send(&req)["value"]["hits"][0]["semanticRank"], 1);
        req["active"] = json!([]);
        assert_eq!(send(&req)["value"]["status"], "insufficient_evidence");
        req["active"] = json!([row(2, "A"), row(3, "B")]);
        assert_eq!(send(&req)["error"], "INVALID_DOCUMENT");
    }

    #[test]
    fn read_distinguishes_absent_and_deleted_rows() {
        let root = Temp::new("migration");
        let mut state = State::default();
        let handle = state
            .apply(
                &root.0,
                Request::Open {
                    workspace: "hotel".into(),
                    ukrainian: false,
                },
            )
            .unwrap()
            .as_u64()
            .unwrap();
        let read = || Request::Read {
            handle,
            id: "terms".into(),
        };
        assert_eq!(state.apply(&root.0, read()).unwrap(), Value::Null);
        state
            .apply(
                &root.0,
                Request::Remove {
                    handle,
                    id: "terms".into(),
                    revision: 3,
                },
            )
            .unwrap();
        assert_eq!(
            state.apply(&root.0, read()).unwrap(),
            json!({"id":"terms","revision":3,"section":null})
        );
    }
    #[test]
    fn native_invoice_fixture() {
        let root = Temp::new("fixture");
        let session = SearchSession::new();
        let send = |req: Value| {
            let reply: Value = serde_json::from_str(
                &session.execute(root.0.to_string_lossy().into(), req.to_string()),
            )
            .unwrap();
            assert!(reply.get("error").is_none(), "{reply}");
            reply["value"].clone()
        };
        let cases: Value =
            serde_json::from_str(include_str!("../../../../fixtures/cases.json")).unwrap();
        let mut workspace = Value::Null;
        let mut handle = Value::Null;
        let mut checked = 0;
        for step in cases["steps"].as_array().unwrap() {
            let op = step["op"].as_str().unwrap();
            if workspace != step["workspace"] || op == "reopen" {
                if !handle.is_null() {
                    send(json!({"op":"close","handle":handle}));
                }
                workspace = step["workspace"].clone();
                handle = send(json!({"op":"open","workspace":workspace}));
            }
            match op {
                "upsert" => {
                    send(
                        json!({"op":op,"handle":handle,"id":step["id"],"revision":step["revision"],"section":{"text":step["quote"],"code":step["code"],"anchor":"p1"}}),
                    );
                }
                "remove" => {
                    send(
                        json!({"op":op,"handle":handle,"id":step["id"],"revision":step["revision"]}),
                    );
                }
                "reopen" => {}
                "search" | "ask" => {
                    let result =
                        send(json!({"op":"invoice","handle":handle,"query":step["query"]}));
                    let expected = &step["expected"];
                    if expected == "insufficient_evidence" {
                        assert_eq!(result, json!({"status":"insufficient_evidence","hits":[]}));
                    } else {
                        assert_eq!(result["status"], "supported");
                        assert_eq!(result["hits"].as_array().unwrap().len(), 1);
                        let hit = &result["hits"][0];
                        assert_eq!(hit["workspace"], workspace);
                        assert_eq!(json!([hit["id"], hit["revision"], hit["quote"]]), *expected);
                    }
                    checked += 1;
                }
                _ => panic!("unrecognized fixture operation"),
            }
        }
        assert_eq!(checked, 7);
    }

    #[test]
    fn partial_staging_file_does_not_replace_committed_row() {
        let root = Temp::new("staging");
        let mut ws = Workspace::open(&root.0, "hotel".into()).unwrap();
        ws.write(row(1, "original")).unwrap();
        fs::write(ws.dir.join("pending"), b"{").unwrap();
        drop(ws);
        let mut reopened = Workspace::open(&root.0, "hotel".into()).unwrap();
        assert_eq!(reopened.rows["terms"].revision, 1);
        reopened.write(row(2, "replacement")).unwrap();
        assert_eq!(reopened.rows["terms"].revision, 2);
    }

    #[test]
    fn durable_revisions_and_locks() {
        let root = Temp::new("durable");
        let open = || Workspace::open(&root.0, "../hotel".into());
        let mut ws = open().unwrap();
        assert!(matches!(open(), Err("BUSY")));
        ws.write(row(1, "30 days")).unwrap();
        ws.write(row(1, "30 days")).unwrap();
        assert_eq!(ws.write(row(1, "90 days")), Err("CONFLICT"));
        assert_eq!(ws.write(row(2, " ")), Err("INVALID_DOCUMENT"));
        ws.write(row(2, "14 днів")).unwrap();
        drop(ws);
        let mut ws = open().unwrap();
        assert_eq!(
            ws.search("30", None, 1).unwrap()["status"],
            "insufficient_evidence"
        );
        let hit = &ws.search("днів", Some("INV-418"), 1).unwrap()["hits"][0];
        assert_eq!(hit["end"], "14 днів".len());
        assert_eq!(hit["quote"], "14 днів");
        let mut deleted = row(3, "");
        deleted.section = None;
        ws.write(deleted).unwrap();
        drop(ws);
        let mut ws = open().unwrap();
        assert_eq!(ws.write(row(2, "14 днів")), Err("STALE"));
        assert_eq!(
            ws.search("", Some("INV-418"), 1).unwrap()["status"],
            "insufficient_evidence"
        );
        assert_eq!(ws.search("x", None, 26), Err("INVALID_QUERY"));
    }
    #[test]
    fn invalidation_and_repeated_close() {
        let root = Temp::new("session");
        let session = SearchSession::new();
        let send = |req: Value| {
            serde_json::from_str::<Value>(
                &session.execute(root.0.to_string_lossy().into(), req.to_string()),
            )
            .unwrap()
        };
        for n in 1..=100 {
            assert_eq!(send(json!({"op":"open","workspace":"a"}))["value"], n);
            assert!(send(json!({"op":"close","handle":n}))["error"].is_null());
        }
        let a = send(json!({"op":"open","workspace":"a"}));
        let b = send(json!({"op":"open","workspace":"b"}));
        assert_eq!(
            send(json!({"op":"close","handle":a["value"]}))["error"],
            "CLOSED"
        );
        assert_eq!(
            send(json!({"op":"search","handle":b["value"],"query":"x","limit":1}))["value"]["status"],
            "insufficient_evidence"
        );
    }
    #[test]
    fn memory_budget_applies_before_commit_and_reopen() {
        let root = Temp::new("budget");
        let open = |budget| Workspace::open_with(&root.0, "test".into(), false, budget);
        let mut ws = open(5000).unwrap();
        ws.write(row(1, "original")).unwrap();
        let large = "word ".repeat(100);
        assert_eq!(ws.write(row(2, &large)), Err("INDEX_LIMIT"));
        assert_eq!(
            ws.search("original", None, 1).unwrap()["hits"][0]["revision"],
            1
        );
        drop(ws);
        assert!(matches!(open(100), Err("INDEX_LIMIT")));
        let mut ws = open(5000).unwrap();
        assert_eq!(ws.rows["terms"].revision, 1);
        for revision in 2..12 {
            ws.write(row(revision, "changed")).unwrap();
        }
        let before = ws.row_units;
        ws.write(Row {
            id: "terms".into(),
            revision: 12,
            section: None,
        })
        .unwrap();
        assert!(ws.row_units < before);
        ws.write(row(13, "restored")).unwrap();
    }
    #[test]
    fn unicode_matching_keeps_byte_ranges_and_exact_metadata() {
        let root = Temp::new("unicode");
        let mut ws = Workspace::open_with(&root.0, "test".into(), true, INDEX_LIMIT).unwrap();
        let text = "Краи\u{306} 3 дні";
        ws.write(row(1, text)).unwrap();
        let result = ws.search("край днів", Some("INV-418"), 1).unwrap();
        assert_eq!(result["hits"][0]["quote"], text);
        assert_eq!(result["hits"][0]["end"], text.len());
        assert_eq!(
            ws.search("край", Some("INV-４１８"), 1).unwrap()["status"],
            "insufficient_evidence"
        );
    }
    #[test]
    fn failed_write_and_corrupt_file() {
        let root = Temp::new("io");
        let mut ws = Workspace::open(&root.0, "a".into()).unwrap();
        ws.write(row(1, "original")).unwrap();
        fs::create_dir(ws.dir.join("pending")).unwrap();
        assert_eq!(ws.write(row(2, "changed")), Err("IO"));
        assert_eq!(
            ws.search("original", None, 1).unwrap()["hits"][0]["revision"],
            1
        );
        fs::write(ws.path("terms"), b"{").unwrap();
        drop(ws);
        assert!(matches!(
            Workspace::open(&root.0, "a".into()),
            Err("CORRUPT")
        ));
    }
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
    let tmp = tests::Temp::new("memory");
    let open = || Workspace::open(&tmp.0, "profile".into()).unwrap();
    let mut ws = open();
    sample("empty");
    let text = "Payment is due in 14 days from receipt of this invoice please include the reference number and contact the supplier for delivery details";
    for i in 0..10000 {
        let row = Row {
            id: format!("document-{i:032}"),
            revision: 1,
            section: Some(Section {
                text: text.into(),
                anchor: "terms".into(),
                code: format!("INV-{i}"),
            }),
        };
        // Prepare the same on-disk fixture without timing ten thousand syncs.
        fs::write(ws.path(&row.id), serde_json::to_vec(&row).unwrap()).unwrap();
    }
    drop(ws);
    for pass in 1..=3 {
        ws = open();
        sample(&format!("open-{pass}"));
        for _ in 0..50 {
            assert_eq!(
                ws.search("payment", None, 5).unwrap()["hits"]
                    .as_array()
                    .unwrap()
                    .len(),
                5
            );
        }
        sample("searched");
        if pass == 3 {
            for i in 0..10000 {
                ws.install(Row {
                    id: format!("document-{i:032}"),
                    revision: 2,
                    section: None,
                });
            }
            assert_eq!(
                ws.search("payment", None, 1).unwrap()["status"],
                "insufficient_evidence"
            );
            sample("removed-in-memory");
        }
        drop(ws);
        sample("closed");
    }
}
