#[path = "support/lexical_index.rs"]
mod lexical_index;
use evidence_core::lexical::ukrainian_terms;
use lexical_index::LexicalIndex;
use std::sync::Arc;

#[test]
fn filter_before_limit_and_clean_postings() {
    let mut index = LexicalIndex::default();
    index.replace("a", None, Some(("Оплата Київ", "REF-4180")));
    index.replace("b", None, Some(("оплата Київ", "REF-418")));
    assert_eq!(index.search("ОПЛАТА Київ", Some("REF-418"), 1), ["b"]);
    assert_eq!(index.search("ref-418", None, 1), ["b"]);
    assert!(index.search("!!!", Some("REF-418"), 1).is_empty());
    index.replace("b", Some(("оплата Київ", "REF-418")), None);
    index.replace("a", Some(("Оплата Київ", "REF-4180")), None);
    assert!(index.words.is_empty() && index.codes.is_empty());
}

#[test]
fn relevance_before_limit_and_updates() {
    let mut index = LexicalIndex::default();
    let long = ("pay later with a valid receipt", "X");
    let short = ("pay pay", "X");
    index.replace("a", None, Some(long));
    index.replace("b", None, Some(("pay later", "Y")));
    index.replace("z", None, Some(short));
    assert_eq!(index.search("pay", None, 1), ["z"]);
    assert_eq!(index.search("pay", Some("X"), 2), ["z", "a"]);
    index.replace("z", Some(short), Some(long));
    assert_eq!(index.search("pay", Some("X"), 2), ["a", "z"]);
    assert_eq!(index.search("", Some("X"), 1), ["a"]);
}

#[test]
fn normalization_and_opt_in_ukrainian_keep_codes_exact() {
    let mut plain = LexicalIndex::default();
    let mut uk = LexicalIndex::with_analyzer(ukrainian_terms);
    for index in [&mut plain, &mut uk] {
        index.replace("a", None, Some(("краи\u{306} дні １２", "REF-4180")));
        assert_eq!(index.search("КРАЙ 12", None, 1), ["a"]);
        for code in ["REF-418", "ref-4180", "REF-４１８０"] {
            assert!(index.search("край", Some(code), 1).is_empty());
        }
    }
    assert!(plain.search("днів", None, 1).is_empty());
    assert_eq!(uk.search("днів", Some("REF-4180"), 1), ["a"]);
}

#[test]
fn shared_ids_release_and_budget_tracks_unique_terms() {
    let mut index = LexicalIndex::default();
    let original = ("one two three", "X");
    let repeat = ("one one one", "X");
    assert!(
        index.projected_units(None, Some(original)) > index.projected_units(None, Some(repeat))
    );
    index.replace("item", None, Some(original));
    let id = Arc::downgrade(index.lengths.keys().next().unwrap());
    assert!(Arc::ptr_eq(
        index.lengths.keys().next().unwrap(),
        index.words["one"].keys().next().unwrap()
    ));
    let estimate = index.projected_units(Some(original), Some(repeat));
    index.replace("item", Some(original), Some(repeat));
    assert!(id.upgrade().is_none());
    assert_eq!(estimate, index.projected_units(None, None));
    index.replace("other", None, Some(repeat));
    let remaining = index.projected_units(Some(repeat), None);
    index.replace("item", Some(repeat), None);
    assert_eq!(remaining, index.projected_units(None, None));
    index.replace("other", Some(repeat), None);
    assert_eq!(index.projected_units(None, None), 0);
}
