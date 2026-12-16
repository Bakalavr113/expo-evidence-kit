//! One table for where an exact code ends. A wrong `supported` here cites another document.
mod common;
use common::*;
use evidence_store::*;

const SUPPORTED: &[&str] = &[
    "INV-418",
    "INV-418.",
    "INV-418…",
    "INV-418。",
    "INV-418؟",
    "¿INV-418?",
    "(INV-418)",
    "«INV-418»?",
    "„INV-418“",
    "‹INV-418›",
    "**INV-418**",
    "#INV-418",
    "№INV-418",
    "INV-418\u{200b}",
    "\u{200e}INV-418\u{200e}",
    "INV-418's",
    "INV-418’s total",
    "INV-418, INV-418?",
    "INV-418,INV-418",
    "INV-418;INV-418",
    "INV-418\nдалі",
    "INV-418 — коли?",
    "INV-418 — 2 дні?",
    "INV-418— коли?",
    "INV-418—коли?",
    "INV-418–коли?",
    "INV-418—Коли?",
    "INV-418—מתי?",
    "рахунок—INV-418",
    "(INV-418)—коли?",
];

const REFUSED: &[&str] = &[
    "INV-418/2",
    "INV-418//2",
    "INV-418/-2",
    "INV-418/_2",
    "INV-418/a",
    "INV-418.1",
    "INV-418:7",
    "INV-418+9",
    "INV-418#3",
    "INV-418№2",
    "INV-418(2)",
    "INV-418,5",
    "INV-418;5",
    "INV-418²",
    "INV-418\u{301}",
    "INV-418\u{200b}9",
    "INV-418\u{200b}\u{200b}9",
    "INV-418\u{2060}\u{200b}/9",
    "INV-418's/2",
    "INV-418--2",
    // Phones replace two hyphens with a dash, so a dash can join a suffix.
    "INV-418—2",
    "INV-418–2",
    "INV-418——2",
    "INV-418—A",
    "INV-418—AB",
    "INV-418—2а",
    "INV-418—/2",
    "INV-418’s—2",
    "INV-418–420",
    "2026—INV-418",
    "A—INV-418",
    "2026/INV-418",
    "A.INV-418",
    "7\u{200b}INV-418",
    "INV-418/INV-419",
    "INV-418,INV-419",
    "INV-418–INV-419",
    "INV-418 inv-9",
    "INV-418 INV-",
];

#[test]
fn only_a_whole_code_is_supported() {
    let root = Root::new("codes");
    let mut ws = open(
        &root,
        "hotel",
        WorkspaceConfig {
            code_pattern: Some(invoices()),
            ..Default::default()
        },
    );
    ws.apply(&[whole("a", 1, "14 days", &["INV-418"], None, None)])
        .unwrap();
    let mut wrong = vec![];
    for (expected, texts) in [(true, SUPPORTED), (false, REFUSED)] {
        for &text in texts {
            // The same question must get the same decision inside a sentence.
            for text in [text.to_owned(), format!("when is {text} due")] {
                let q = Query {
                    text: text.clone(),
                    limit: 5,
                    ..Default::default()
                };
                for answer in [ws.lookup_code(&q).unwrap(), ws.query(&q).unwrap()] {
                    let ok = match answer {
                        Answer::Supported { .. } => expected,
                        Answer::InsufficientEvidence { .. } => !expected,
                        Answer::Candidates { .. } => false,
                    };
                    if !ok {
                        wrong.push(format!("{text:?}: {answer:?}"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
