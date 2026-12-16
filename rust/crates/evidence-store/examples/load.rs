#[path = "../tests/common/mod.rs"]
mod common;
use common::*;
use evidence_store::*;
fn main() {
    let root = Root::new("load");
    let config = WorkspaceConfig {
        embedding_model: Some("bench".into()),
        dimension: Some(384),
        ..Default::default()
    };
    let mut ws = open(&root, "hotel", config.clone());
    let mut seed = 42u32;
    for start in (0..100000).step_by(100) {
        ws.apply(
            &(start..start + 100)
                .map(|id| {
                    whole(
                        &id.to_string(),
                        1,
                        "Payment due",
                        &[],
                        None,
                        Some(
                            (0..384)
                                .map(|_| {
                                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                                    seed as i32 as f32
                                })
                                .collect(),
                        ),
                    )
                })
                .collect::<Vec<_>>(),
        )
        .unwrap();
    }
    drop(ws);
    let start = std::time::Instant::now();
    let ws = open(&root, "hotel", config);
    ws.wait_for_vectors().unwrap();
    println!("loaded {:?} pid {}", start.elapsed(), std::process::id());
    std::thread::sleep(std::time::Duration::from_secs(3));
    drop(ws);
}
