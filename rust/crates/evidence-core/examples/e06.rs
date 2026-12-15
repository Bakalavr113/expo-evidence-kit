//! Host-only index comparison. Run with tools/e06/compare.mjs.
#[path = "../tests/support/lexical_index.rs"]
mod lexical_index;
use lexical_index::LexicalIndex;
use std::{hint::black_box, time::Instant};

fn main() {
    let mut index = LexicalIndex::default();
    let mut start = 0;
    for size in [1_000, 10_000, 100_000] {
        for i in start..size {
            index.replace(
                &format!("{i:06}"),
                None,
                Some((
                    &format!("payment due in 14 days for contract{i}"),
                    &format!("INV-{i}"),
                )),
            );
        }
        start = size;
        for kind in ["code", "rare", "common", "missing"] {
            let mut times = Vec::new();
            for j in 0..55 {
                let i = (j * 7919 + 418) % size;
                let query = match kind {
                    "code" => format!("INV-{i}"),
                    "rare" => format!("contract{i}"),
                    "common" => "payment".to_owned(),
                    _ => format!("INV-{}", size + i),
                };
                let begin = Instant::now();
                let ids = if matches!(kind, "code" | "missing") {
                    index.search("", Some(black_box(&query)), 2)
                } else {
                    index.search(black_box(&query), None, 5)
                };
                let elapsed = begin.elapsed().as_nanos();
                match kind {
                    "common" => assert_eq!(ids, ["000000", "000001", "000002", "000003", "000004"]),
                    "missing" => assert!(ids.is_empty()),
                    _ => assert_eq!(ids, [format!("{i:06}")]),
                }
                if j >= 5 {
                    times.push(elapsed);
                }
            }
            times.sort_unstable();
            println!("{size} {kind} {} {}", times[24], times[47]);
        }
    }
}
