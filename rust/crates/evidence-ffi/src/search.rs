//! One active workspace per module. Only the native wrapper supplies the storage root.
use evidence_core::{
    evidence::{Candidate, Outcome, Snapshot},
    store::{DocumentId, WorkspaceId},
};
use evidence_store::{
    Analyzer, Answer, CodeBody, CodePattern, OpenOptions, Query, StoreError, Workspace,
    WorkspaceConfig,
    legacy::{LegacySection as Section, Row},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path, sync::Mutex};
#[cfg(test)]
use std::{fs, path::PathBuf};
type Reply = Result<Value, &'static str>;

fn valid(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.contains('\0')
}
fn error(e: StoreError) -> &'static str {
    match e {
        StoreError::Busy => "BUSY",
        StoreError::Closed => "CLOSED",
        StoreError::Corrupt => "CORRUPT",
        StoreError::Io | StoreError::Unimplemented => "IO",
        StoreError::Stale { .. } => "STALE",
        StoreError::Conflict { .. } => "CONFLICT",
        StoreError::Invalid(_) => "INVALID_DOCUMENT",
        StoreError::ConfigMismatch => "INVALID_WORKSPACE",
    }
}

fn default_pattern() -> CodePattern {
    CodePattern {
        prefix: "INV-".into(),
        body: CodeBody::Digits,
    }
}

#[cfg(test)]
fn open(root: &Path, name: String, ukrainian: bool) -> Result<Workspace, &'static str> {
    open_with_pattern(root, name, ukrainian, default_pattern())
}

fn open_with_pattern(
    root: &Path,
    name: String,
    ukrainian: bool,
    pattern: CodePattern,
) -> Result<Workspace, &'static str> {
    if !valid(&name, 96) {
        return Err("INVALID_WORKSPACE");
    }
    Workspace::open(OpenOptions {
        root: root.into(),
        workspace: name,
        config: WorkspaceConfig {
            analyzer: if ukrainian {
                Analyzer::Ukrainian
            } else {
                Analyzer::Plain
            },
            code_pattern: Some(pattern),
            ..Default::default()
        },
    })
    .map_err(error)
}

trait JsonApi {
    fn write(&mut self, row: Row) -> Reply;
    fn search(&self, query: &str, code: Option<&str>, limit: usize) -> Reply;
    fn lookup_code(&self, query: &str) -> Reply;
    fn citations(&self, ids: Vec<String>) -> Reply;
}

impl JsonApi for Workspace {
    fn write(&mut self, row: Row) -> Reply {
        self.apply(&[row.into_change().map_err(error)?])
            .map_err(error)?;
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
        self.citations(self.keyword_ids(query, code, limit).map_err(error)?)
    }
    fn lookup_code(&self, query: &str) -> Reply {
        if query.len() > 1024 || query.contains('\0') {
            return Err("INVALID_QUERY");
        }
        let answer = self
            .query(&Query {
                text: query.into(),
                limit: 1,
                ..Default::default()
            })
            .map_err(error)?;
        let ids = match answer {
            Answer::Supported { citations, .. } => {
                citations.into_iter().map(|c| c.document).collect()
            }
            _ => vec![],
        };
        self.citations(ids)
    }
    fn citations(&self, ids: Vec<String>) -> Reply {
        let mut hits = Vec::new();
        for id in ids {
            let row = self.read_row(&id).map_err(error)?.ok_or("CORRUPT")?;
            let s = row.section.ok_or("CORRUPT")?;
            hits.push(
                json!({"workspace":self.name(),"id":id,"revision":row.revision,"anchor":s.anchor,
 "code":s.code,"quote":s.text,"start":0,"end":s.text.len()}),
            );
        }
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
    Migration {
        handle: u64,
    },
    Read {
        handle: u64,
        id: String,
    },
    Open {
        workspace: String,
        #[serde(default)]
        ukrainian: bool,
        #[serde(rename = "codePattern", default = "default_pattern")]
        code_pattern: CodePattern,
    },
    #[serde(rename = "changeCodePattern")]
    ChangeCodePattern {
        handle: u64,
        #[serde(rename = "codePattern")]
        code_pattern: CodePattern,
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
    #[serde(rename = "lookupCode", alias = "invoice")]
    LookupCode {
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
            Request::ChangeCodePattern { handle, .. }
            | Request::Migration { handle }
            | Request::Read { handle, .. }
            | Request::Close { handle }
            | Request::LookupCode { handle, .. }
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
            Request::ChangeCodePattern { code_pattern, .. } => {
                let removed = self
                    .active
                    .as_mut()
                    .ok_or("CLOSED")?
                    .change_code_pattern(code_pattern)
                    .map_err(error)?;
                Ok(json!(removed))
            }
            Request::Migration { .. } => Ok(json!(
                self.active
                    .as_ref()
                    .ok_or("CLOSED")?
                    .migration_skipped_codes()
            )),
            Request::Read { id, .. } => {
                if !valid(&id, 96) {
                    return Err("INVALID_DOCUMENT");
                }
                Ok(json!(
                    self.active
                        .as_ref()
                        .ok_or("CLOSED")?
                        .read_row(&id)
                        .map_err(error)?
                ))
            }
            Request::Open {
                workspace,
                ukrainian,
                code_pattern,
            } => {
                self.active = None;
                self.generation += 1;
                self.active = Some(open_with_pattern(root, workspace, ukrainian, code_pattern)?);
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
            Request::LookupCode { query, .. } => {
                self.active.as_ref().ok_or("CLOSED")?.lookup_code(&query)
            }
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
                    code_pattern: default_pattern(),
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
        let mut state = State::default();
        for handle in 1..=2 {
            state
                .apply(
                    &root.0,
                    Request::Open {
                        workspace: "a".into(),
                        ukrainian: false,
                        code_pattern: default_pattern(),
                    },
                )
                .unwrap();
            assert_eq!(
                state.apply(&root.0, Request::Migration { handle }).unwrap(),
                1
            );
            assert_eq!(
                state.apply(&root.0, Request::Migration { handle: handle - 1 }),
                Err("CLOSED")
            );
            let value = state
                .apply(
                    &root.0,
                    Request::Read {
                        handle,
                        id: "terms".into(),
                    },
                )
                .unwrap();
            assert_eq!(value["section"]["code"], "");
            assert_eq!(value["section"]["text"], "original");
        }
    }

    #[test]
    fn change_pattern_through_the_native_protocol() {
        let root = Temp::new("patterns");
        let session = SearchSession::new();
        let send = |req: Value| {
            serde_json::from_str::<Value>(
                &session.execute(root.0.to_string_lossy().into(), req.to_string()),
            )
            .unwrap()
        };
        let pattern = json!({"prefix":"PO-","body":"alphanumeric"});
        let default_open = json!({"op":"open","workspace":"shop"});
        let handle = send(default_open.clone())["value"].clone();
        let write = |id: &str, code: &str| {
            send(
                json!({"op":"upsert","handle":handle,"id":id,"revision":1,"section":{"anchor":"p","text":"Due","code":code}}),
            )
        };
        assert_eq!(write("one", "INV-1"), json!({"value":null}));
        assert_eq!(
            send(json!({"op":"changeCodePattern","handle":handle,"codePattern":pattern})),
            json!({"value":1})
        );
        assert_eq!(write("two", "INV-2")["error"], "INVALID_DOCUMENT");
        assert_eq!(write("two", "PO-A7"), json!({"value":null}));
        assert_eq!(send(default_open)["error"], "INVALID_WORKSPACE");
        let reopened = send(json!({"op":"open","workspace":"shop","codePattern":pattern}));
        let result = send(
            json!({"op":"lookupCode","handle":reopened["value"],"query":"When is PO-A7 due?"}),
        );
        assert_eq!(result["value"]["hits"][0]["code"], "PO-A7");
        assert_eq!(
            send(json!({"op":"changeCodePattern","handle":handle,"codePattern":pattern}))["error"],
            "CLOSED"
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
        let dir = root.0.join("evidence-v1/686f74656c");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("7465726d73.json"),
            serde_json::to_vec(&row(1, "original")).unwrap(),
        )
        .unwrap();
        fs::write(dir.join("pending"), b"{").unwrap();
        let mut reopened = open(&root.0, "hotel".into(), false).unwrap();
        assert_eq!(reopened.read_row("terms").unwrap().unwrap().revision, 1);
        reopened.write(row(2, "replacement")).unwrap();
        assert_eq!(reopened.read_row("terms").unwrap().unwrap().revision, 2);
    }

    #[test]
    fn durable_revisions_and_locks() {
        let root = Temp::new("durable");
        let open = || super::open(&root.0, "../hotel".into(), false);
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
    fn large_revision_reopens_and_restores_after_deletion() {
        let root = Temp::new("large");
        let mut ws = open(&root.0, "test".into(), false).unwrap();
        ws.write(row(1, "original")).unwrap();
        let large = "word ".repeat(3200);
        ws.write(row(2, &large)).unwrap();
        drop(ws);
        let mut ws = open(&root.0, "test".into(), false).unwrap();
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
        let mut ws = open(&root.0, "test".into(), true).unwrap();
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
        let mut ws = open(&root.0, "a".into(), false).unwrap();
        ws.write(row(1, "original")).unwrap();
        let path = root.0.join("evidence-v2/61.sqlite");
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("CREATE TRIGGER fail BEFORE INSERT ON revisions BEGIN SELECT RAISE(ABORT,'write failure'); END;").unwrap();
        drop(db);
        assert_eq!(ws.write(row(2, "changed")), Err("IO"));
        assert_eq!(
            ws.search("original", None, 1).unwrap()["hits"][0]["revision"],
            1
        );
        drop(ws);
        fs::write(path, b"{").unwrap();
        assert!(matches!(open(&root.0, "a".into(), false), Err("CORRUPT")));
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
    let open = || self::open(&tmp.0, "profile".into(), false).unwrap();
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
        ws.write(row).unwrap();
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
                ws.write(Row {
                    id: format!("document-{i:032}"),
                    revision: 2,
                    section: None,
                })
                .unwrap();
            }
            assert_eq!(
                ws.search("payment", None, 1).unwrap()["status"],
                "insufficient_evidence"
            );
            sample("removed");
        }
        drop(ws);
        sample("closed");
    }
}
