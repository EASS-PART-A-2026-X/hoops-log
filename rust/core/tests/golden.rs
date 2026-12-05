//! The Rust side of the phase 0 gate: every point of the recorded Python court answers.

use hoops_core::court::{shot_type_of, zone_of};

#[test]
fn golden_court_file_replays() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../equiv/reference/court_golden.csv");
    let text = std::fs::read_to_string(path).expect("court_golden.csv");
    let mut rows = 0;
    let mut bad = Vec::new();
    for line in text.lines().skip(1) {
        let f: Vec<&str> = line.split(',').collect();
        let (x, y): (f64, f64) = (f[0].parse().unwrap(), f[1].parse().unwrap());
        if zone_of(x, y).as_str() != f[2] || shot_type_of(x, y).as_str() != f[3] {
            bad.push(line.to_string());
        }
        rows += 1;
    }
    assert!(bad.is_empty(), "{} of {rows} points differ, first: {}", bad.len(), bad[0]);
    assert!(rows > 14000);
}
