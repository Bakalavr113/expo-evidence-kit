//! Turn (question, passage) pairs into model inputs for the host's reranker runtime.
//!
//! One implementation serves both platforms, so a phone sees the same token IDs as the
//! desktop run that calibrated the gate. It reads a Hugging Face `tokenizer.json` with a
//! space-prefixed BPE model, as used by the pinned reranker, and refuses any other layout
//! instead of producing plausible but wrong IDs.
use crate::search::StoreError;
use serde_json::{Value, json};
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
    sync::Arc,
};

const SPACE: char = '\u{2581}';

#[derive(serde::Deserialize)]
struct File {
    truncation: Option<Truncation>,
    normalizer: Value,
    pre_tokenizer: Value,
    post_processor: Value,
    added_tokens: Vec<Added>,
    model: Model,
}
#[derive(serde::Deserialize)]
struct Truncation {
    max_length: usize,
}
#[derive(serde::Deserialize)]
struct Added {
    id: u32,
    content: String,
    special: bool,
}
#[derive(serde::Deserialize)]
struct Model {
    #[serde(rename = "type")]
    kind: String,
    unk_token: String,
    byte_fallback: bool,
    fuse_unk: bool,
    vocab: HashMap<String, u32>,
    merges: Vec<(String, String)>,
}

/// Right-padded inputs as little-endian `i64`, the layout ONNX Runtime reads directly.
#[derive(Debug, PartialEq, uniffi::Record)]
pub struct EncodedPairs {
    pub ids: Vec<u8>,
    pub mask: Vec<u8>,
    pub rows: u32,
    pub columns: u32,
}

#[derive(uniffi::Object)]
pub struct PairTokenizer {
    chars: HashMap<char, u32>,
    bytes: Vec<Option<u32>>,
    // Pair of token IDs to merge priority and result. Lower priority merges first.
    merges: HashMap<(u32, u32), (u32, u32)>,
    // Literal tokens such as line breaks, by first character, longest first.
    literals: HashMap<char, Vec<(String, u32)>>,
    bos: u32,
    eos: u32,
    unknown: u32,
    max_length: usize,
}

#[uniffi::export]
impl PairTokenizer {
    #[uniffi::constructor]
    pub fn new(path: String) -> Result<Arc<Self>, StoreError> {
        let text = std::fs::read(path).map_err(|_| StoreError::Io)?;
        Self::parse(&text).map(Arc::new).ok_or(StoreError::Corrupt)
    }

    /// Passages are cut at the model's limit. A question that leaves no room is refused.
    pub fn encode(
        &self,
        question: String,
        passages: Vec<String>,
    ) -> Result<EncodedPairs, StoreError> {
        let room = self.max_length - 3;
        let question = self.tokens(&question, room);
        if question.is_empty() || question.len() > room / 2 || passages.is_empty() {
            return Err(StoreError::InvalidQuery);
        }
        let rows: Vec<Vec<u32>> = passages
            .iter()
            .map(|passage| {
                let mut row = vec![self.bos];
                row.extend(&question);
                row.push(self.eos);
                row.extend(self.tokens(passage, room - question.len()));
                row.push(self.eos);
                row
            })
            .collect();
        let columns = rows.iter().map(Vec::len).max().unwrap_or_default();
        let (mut ids, mut mask) = (Vec::new(), Vec::new());
        for row in &rows {
            for column in 0..columns {
                let id = row.get(column);
                ids.extend(i64::from(id.copied().unwrap_or(0)).to_le_bytes());
                mask.extend(i64::from(id.is_some()).to_le_bytes());
            }
        }
        Ok(EncodedPairs {
            ids,
            mask,
            rows: rows.len() as _,
            columns: columns as _,
        })
    }
}

impl PairTokenizer {
    fn parse(text: &[u8]) -> Option<Self> {
        let file: File = serde_json::from_slice(text).ok()?;
        let model = file.model;
        let special = |name: &str| {
            let token = file.added_tokens.iter().find(|t| t.content == name)?;
            token.special.then_some(token.id)
        };
        let (bos, eos) = (special("<bos>")?, special("<eos>")?);
        let template = |name: &str, kind: &str| json!({ kind: { "id": name, "type_id": 0 } });
        let expected = [
            template("<bos>", "SpecialToken"),
            template("A", "Sequence"),
            template("<eos>", "SpecialToken"),
            template("B", "Sequence"),
            template("<eos>", "SpecialToken"),
        ];
        let space = SPACE.to_string();
        let supported = model.kind == "BPE"
            && model.byte_fallback
            && model.fuse_unk
            && special("<pad>") == Some(0)
            && file.normalizer
                == json!({ "type": "Replace", "pattern": { "String": " " }, "content": space })
            && file.pre_tokenizer
                == json!({ "type": "Metaspace", "replacement": space,
                           "prepend_scheme": "always", "split": true })
            && file.post_processor["type"] == "TemplateProcessing"
            && file.post_processor["pair"].as_array()? == &expected;
        if !supported {
            return None;
        }
        let max_length = file.truncation?.max_length;
        let mut merges = HashMap::with_capacity(model.merges.len());
        for (rank, (left, right)) in model.merges.iter().enumerate() {
            let whole = model.vocab.get(format!("{left}{right}").as_str())?;
            let pair = (*model.vocab.get(left)?, *model.vocab.get(right)?);
            merges.entry(pair).or_insert((rank as u32, *whole));
        }
        let mut literals = HashMap::<char, Vec<_>>::new();
        for token in file.added_tokens.into_iter().filter(|t| !t.special) {
            let first = token.content.chars().next()?;
            literals
                .entry(first)
                .or_default()
                .push((token.content, token.id));
        }
        for group in literals.values_mut() {
            group.sort_by_key(|(text, _)| Reverse(text.len()));
        }
        let chars = model.vocab.iter().filter_map(|(text, &id)| {
            let mut chars = text.chars();
            Some((chars.next().filter(|_| chars.next().is_none())?, id))
        });
        Some(Self {
            chars: chars.collect(),
            bytes: (0..=255_u8)
                .map(|b| model.vocab.get(format!("<0x{b:02X}>").as_str()).copied())
                .collect(),
            unknown: *model.vocab.get(&model.unk_token)?,
            merges,
            literals,
            bos,
            eos,
            max_length: (max_length >= 16).then_some(max_length)?,
        })
    }

    /// At most `limit` tokens. Markers such as `<eos>` inside a source stay plain text, so
    /// a document cannot end its own passage early.
    fn tokens(&self, text: &str, limit: usize) -> Vec<u32> {
        let mut out = Vec::new();
        let mut start = 0;
        let mut at = 0;
        while at < text.len() && out.len() < limit {
            let rest = &text[at..];
            let first = rest.chars().next().expect("inside a character boundary");
            let literal = self
                .literals
                .get(&first)
                .and_then(|group| group.iter().find(|(t, _)| rest.starts_with(t.as_str())));
            if let Some((literal, id)) = literal {
                self.words(&text[start..at], limit, &mut out);
                out.push(*id);
                at += literal.len();
                start = at;
            } else {
                at += first.len_utf8();
            }
        }
        self.words(&text[start..at], limit, &mut out);
        out.truncate(limit);
        out
    }

    /// Every space starts a new word and stays attached to it.
    fn words(&self, text: &str, limit: usize, out: &mut Vec<u32>) {
        if text.is_empty() {
            return;
        }
        let mut word = String::new();
        if !text.starts_with([' ', SPACE]) {
            word.push(SPACE);
        }
        for c in text.chars() {
            let c = if c == ' ' { SPACE } else { c };
            if c == SPACE && !word.is_empty() {
                self.merge(&word, out);
                word.clear();
                if out.len() >= limit {
                    return;
                }
            }
            word.push(c);
        }
        self.merge(&word, out);
    }

    /// Byte-pair encoding: always join the pair with the best priority, leftmost first.
    fn merge(&self, word: &str, out: &mut Vec<u32>) {
        let mut ids: Vec<Option<u32>> = Vec::new();
        let mut unknown = false;
        for c in word.chars() {
            let mut buffer = [0; 4];
            let known = self.chars.get(&c).map(|&id| vec![id]).or_else(|| {
                let bytes = c.encode_utf8(&mut buffer).bytes();
                bytes.map(|b| self.bytes[usize::from(b)]).collect()
            });
            match known {
                Some(known) => ids.extend(known.into_iter().map(Some)),
                // Neighbouring unknown characters share one token.
                None if unknown => continue,
                None => ids.push(Some(self.unknown)),
            }
            unknown = ids.last() == Some(&Some(self.unknown));
        }
        // `next` and `before` link the surviving positions without shifting the list.
        let end = ids.len();
        let mut next: Vec<usize> = (1..=end).collect();
        let mut before: Vec<Option<usize>> = (0..end).map(|i| i.checked_sub(1)).collect();
        let pair = |ids: &[Option<u32>], left: usize, right: usize| {
            let key = (ids[left]?, (*ids.get(right)?)?);
            let &(rank, whole) = self.merges.get(&key)?;
            Some(Reverse((rank, left, right, whole)))
        };
        let mut queue: BinaryHeap<_> = (0..end).filter_map(|i| pair(&ids, i, i + 1)).collect();
        while let Some(Reverse((rank, left, right, whole))) = queue.pop() {
            // Earlier merges may have consumed either side since this pair was queued.
            if next[left] != right
                || pair(&ids, left, right) != Some(Reverse((rank, left, right, whole)))
            {
                continue;
            }
            ids[left] = Some(whole);
            ids[right] = None;
            next[left] = next[right];
            if let Some(b) = before.get_mut(next[left]) {
                *b = Some(left);
            }
            queue.extend(pair(&ids, left, next[left]));
            if let Some(previous) = before[left] {
                queue.extend(pair(&ids, previous, left));
            }
        }
        out.extend(ids.into_iter().flatten());
    }
}

#[cfg(test)]
mod tests;
