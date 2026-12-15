//! The SQLite index must agree with the in-memory reference on real words.
mod common;
#[path = "../../evidence-core/tests/support/lexical_index.rs"]
mod lexical_index;
use common::*;
use lexical_index::LexicalIndex;

const WORDS: &[&str] = &[
    // Pairs differ by one mark, letter or vowel sign.
    "оплата",
    "сплата",
    "ґанок",
    "ганок",
    "їжа",
    "іжа",
    "край",
    "краи",
    "ёлка",
    "елка",
    "café",
    "cafe",
    "über",
    "uber",
    "straße",
    "strasse",
    "naïve",
    "naive",
    "łódź",
    "lodz",
    "दिन",
    "दान",
    "दुकान",
    "किताब",
    "कुताब",
    "হিসাব",
    "হাসব",
    "தமிழ்",
    "தமழ",
    "น้ำ",
    "น้า",
    "ที่",
    "ที",
    "مُدير",
    "مدير",
    "שלום",
    "שָׁלוֹם",
    "支払",
    "支払い",
    "결제",
    "결재",
    "14",
    "１４",
    "2²",
    "ﬁnal",
    "final",
];

#[test]
fn words_match_the_reference_index() {
    let root = Root::new("words");
    let mut store = open(&root, "a", Default::default());
    let mut reference = LexicalIndex::default();
    for (i, word) in WORDS.iter().enumerate() {
        let (id, text) = (format!("{i:02}"), format!("before {word}, after"));
        store
            .apply(&[whole(&id, 1, &text, &[], None, None)])
            .unwrap();
        reference.replace(&id, None, Some((&text, "")));
    }
    for word in WORDS {
        let mut found = store.keyword_ids(word, None, WORDS.len()).unwrap();
        found.sort();
        assert_eq!(found, reference.search(word, None, WORDS.len()), "{word}");
    }
}
