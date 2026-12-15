#![allow(dead_code)]
use evidence_store::{
    Change, ChunkInput, CodeBody, CodePattern, OpenOptions, Section, Workspace, WorkspaceConfig,
};
use serde_json::Value;
use std::path::PathBuf;

pub const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/");

pub fn fixture(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(format!("{FIXTURES}{name}")).unwrap()).unwrap()
}

/// A temporary storage root removed on drop.
pub struct Root(pub PathBuf);

impl Root {
    pub fn new(tag: &str) -> Self {
        // The clock alone is too coarse for tests that start together.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "evidence-store-{tag}-{}-{nanos}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn invoices() -> CodePattern {
    CodePattern {
        prefix: "INV-".into(),
        body: CodeBody::Digits,
    }
}

pub fn open(root: &Root, workspace: &str, config: WorkspaceConfig) -> Workspace {
    Workspace::open(OpenOptions {
        root: root.0.clone(),
        workspace: workspace.into(),
        config,
    })
    .unwrap()
}

/// One section and one chunk covering the whole text.
pub fn whole(
    id: &str,
    revision: u64,
    text: &str,
    codes: &[&str],
    effective_from: Option<&str>,
    vector: Option<Vec<f32>>,
) -> Change {
    Change::Upsert {
        id: id.into(),
        revision,
        effective_from: effective_from.map(Into::into),
        hash: format!("{revision}:{text}"),
        sections: vec![Section {
            anchor: "body".into(),
            text: text.into(),
        }],
        chunks: vec![ChunkInput {
            anchor: "body".into(),
            start: 0,
            end: text.len(),
            vector,
        }],
        codes: codes.iter().map(|c| (*c).into()).collect(),
    }
}

pub fn floats(value: &Value) -> Vec<f32> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap() as f32)
        .collect()
}

/// Same rule as examples/semantic.rs: the highest revision whose effective_from is
/// not after `date`, unless it is a deletion. Returns (id, revision) pairs.
pub fn eligible(history: &[Value], workspace: &str, date: &str) -> Vec<(String, u64)> {
    let mut current = std::collections::BTreeMap::new();
    for e in history.iter().filter(|e| e["workspace"] == workspace) {
        if e["effective_from"].as_str().unwrap_or("") <= date {
            current.insert(e["id"].as_str().unwrap().to_owned(), e);
        }
    }
    current
        .into_iter()
        .filter(|(_, e)| !e["deleted"].as_bool().unwrap_or(false))
        .map(|(id, e)| (id, e["revision"].as_u64().unwrap()))
        .collect()
}
