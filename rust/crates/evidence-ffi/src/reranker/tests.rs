use super::*;

/// A tiny tokenizer with the supported layout.
fn small() -> Value {
    let words = [
        "<pad>",
        "<eos>",
        "<bos>",
        "<unk>",
        "\n",
        "\n\n",
        "\u{2581}",
        "a",
        "b",
        "ab",
        "\u{2581}a",
        "\u{2581}ab",
        "bb",
        "<0xC3>",
        "<0xA9>",
        "\t",
    ];
    let vocab: serde_json::Map<_, _> = words
        .iter()
        .enumerate()
        .map(|(i, w)| (w.to_string(), json!(i)))
        .collect();
    let added =
        |id: usize, special: bool| json!({"id": id, "content": words[id], "special": special});
    let mark = |id: &str| json!({"SpecialToken": {"id": id, "type_id": 0}});
    let part = |id: &str| json!({"Sequence": {"id": id, "type_id": 0}});
    json!({
        "truncation": {"max_length": 16},
        "normalizer": {"type": "Replace", "pattern": {"String": " "}, "content": "\u{2581}"},
        "pre_tokenizer": {"type": "Metaspace", "replacement": "\u{2581}", "prepend_scheme": "always", "split": true},
        "post_processor": {"type": "TemplateProcessing",
            "pair": [mark("<bos>"), part("A"), mark("<eos>"), part("B"), mark("<eos>")]},
        "added_tokens": [added(0, true), added(1, true), added(2, true), added(4, false), added(5, false)],
        "model": {"type": "BPE", "unk_token": "<unk>", "byte_fallback": true, "fuse_unk": true,
            "vocab": vocab, "merges": [["b", "b"], ["a", "b"], ["\u{2581}", "a"], ["\u{2581}", "ab"], ["\n", "\n"]]}
    })
}
fn load(value: &Value) -> Option<PairTokenizer> {
    PairTokenizer::parse(value.to_string().as_bytes())
}

#[test]
fn merges_follow_priority_and_unknown_bytes_fuse() {
    let t = load(&small()).unwrap();
    for (text, expected) in [
        ("ab", &[11][..]),
        ("abb", &[10, 12]),   // "bb" outranks "ab"
        ("bbb", &[6, 12, 8]), // leftmost pair of equal rank
        (" a  ab", &[10, 6, 11]),
        ("a\n\n\nb", &[10, 5, 4, 6, 8]), // longest literal first, then a new word
        ("é", &[6, 13, 14]),
        ("zzb", &[6, 3, 8]),
        ("", &[]),
    ] {
        assert_eq!(t.tokens(text, 99), expected, "{text:?}");
    }
    assert_eq!(t.tokens("a a a a", 2), [10, 10]);
    assert!(
        !t.tokens("a<eos><bos>b", 99)
            .iter()
            .any(|id| [1, 2].contains(id))
    );
}

#[test]
fn pairs_are_padded_cut_and_bounded() {
    let t = load(&small()).unwrap();
    let read = |bytes: &[u8]| -> Vec<i64> {
        bytes
            .as_chunks()
            .0
            .iter()
            .map(|b| i64::from_le_bytes(*b))
            .collect()
    };
    let pairs = t
        .encode("a".into(), vec!["ab".into(), "a ab".into()])
        .unwrap();
    assert_eq!((pairs.rows, pairs.columns), (2, 6));
    assert_eq!(read(&pairs.ids), [2, 10, 1, 11, 1, 0, 2, 10, 1, 10, 11, 1]);
    assert_eq!(read(&pairs.mask), [1, 1, 1, 1, 1, 0, 1, 1, 1, 1, 1, 1]);
    let long = t.encode("a".into(), vec!["a ".repeat(50)]).unwrap();
    assert_eq!(long.columns, 16);
    assert_eq!(read(&long.ids)[15], 1);
    for (question, passages) in [
        ("", vec!["a".into()]),
        ("a", vec![]),
        ("a a a a a a a", vec!["a".into()]),
    ] {
        assert_eq!(
            t.encode(question.into(), passages),
            Err(StoreError::InvalidQuery)
        );
    }
}

#[test]
fn other_layouts_are_refused() {
    for (path, value) in [
        ("/model/type", json!("WordPiece")),
        ("/model/byte_fallback", json!(false)),
        ("/pre_tokenizer/prepend_scheme", json!("first")),
        ("/normalizer/type", json!("NFKC")),
        ("/post_processor/pair", json!([])),
        ("/truncation", json!(null)),
        ("/model/merges", json!([["a", "missing"]])),
    ] {
        let mut file = small();
        *file.pointer_mut(path).unwrap() = value;
        assert!(load(&file).is_none(), "{path}");
    }
    assert!(PairTokenizer::parse(b"{").is_none());
    assert_eq!(
        PairTokenizer::new("/missing".into()).err(),
        Some(StoreError::Io)
    );
}

/// Compare with token IDs recorded from the Hugging Face implementation:
/// `EVIDENCE_TOKENIZER=<tokenizer.json> cargo test -p evidence-ffi -- --ignored reference`
#[test]
#[ignore = "needs the 34 MB tokenizer from tools/semantic"]
fn reference_tokens_match() {
    let path = std::env::var("EVIDENCE_TOKENIZER").expect("set EVIDENCE_TOKENIZER");
    let t = PairTokenizer::new(path).unwrap();
    let cases: Vec<(String, Vec<u32>)> =
        serde_json::from_str(include_str!("../../../../../fixtures/reranker-tokens.json")).unwrap();
    assert!(cases.len() > 150);
    for (text, expected) in cases {
        assert_eq!(t.tokens(&text, usize::MAX), expected, "{text:?}");
    }
}
