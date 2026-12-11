//! Kani harnesses (ladder step 4: bounded model checking). Run: `cargo kani -p hoops_core`.
//! Inputs are any f64 inside the court (0..=50 by 0..=47 feet), not samples.
// The real `hypot` (a port of CPython's) is too heavy for the solver: the harnesses timed out after
// 25 minutes. Inside the proofs it is replaced by any deterministic function; the properties below
// only need the zone logic to ask the same question the same way. The stand-in `max(|a|, |b|)` draws a
// SQUARE boundary, not a circle, so these harnesses say nothing about where the three-point ARC is. Whether `hypot` returns the right
// number is NOT proved here: that is covered by the Hypothesis and Crossfuzz comparisons with Python.
fn stub_hypot(a: f64, b: f64) -> f64 {
    a.abs().max(b.abs())
}

// 5.25 + sqrt(23.75^2 - 22^2) = 14.1977...: its `sqrt` is also heavy for the solver here, so this one
// harness uses the constant; a normal unit test (corner_length_constant) pins the real value.
fn stub_corner_length() -> f64 {
    14.1977
}

use crate::court::{is_three, shot_type_of, zone_of, ShotType, Zone};

fn court_point() -> (f64, f64) {
    let x: f64 = kani::any();
    let y: f64 = kani::any();
    kani::assume(x >= 0.0 && x <= 50.0 && y >= 0.0 && y <= 47.0);
    (x, y)
}

fn is_three_zone(z: Zone) -> bool {
    matches!(z, Zone::LeftCorner3 | Zone::LeftWing3 | Zone::Top3 | Zone::RightWing3 | Zone::RightCorner3)
}

/// No panic or overflow anywhere in the court, and the answer agrees with `is_three`. Because `zone_of`
/// branches on `is_three`, the agreement itself is nearly true by construction: the value of this
/// harness is "no panic and no float trap on any point of the court", not the equality.
#[kani::proof]
#[kani::stub(crate::pyfloat::hypot, stub_hypot)]
fn zone_agrees_with_is_three() {
    let (x, y) = court_point();
    assert_eq!(is_three_zone(zone_of(x, y)), is_three(x, y));
}

#[kani::proof]
#[kani::stub(crate::pyfloat::hypot, stub_hypot)]
fn shot_type_agrees_with_is_three() {
    let (x, y) = court_point();
    assert_eq!(shot_type_of(x, y) == ShotType::Three, is_three(x, y));
}

/// In the corners (below the point where the arc meets the corner line) a three is exactly
/// "more than 22 ft from the centre line"; no square root is involved.
#[kani::proof]
#[kani::stub(crate::court::corner_length, stub_corner_length)]
#[kani::stub(crate::pyfloat::hypot, stub_hypot)]
fn corner_rule() {
    let x: f64 = kani::any();
    let y: f64 = kani::any();
    kani::assume(x >= 0.0 && x <= 50.0 && y >= 0.0 && y <= crate::court::corner_length());
    assert_eq!(is_three(x, y), (x - 25.0).abs() > 22.0);
}

/// In the corners a three is on the left of the hoop's centre line exactly when the zone is the LEFT corner.
#[kani::proof]
#[kani::stub(crate::court::corner_length, stub_corner_length)]
#[kani::stub(crate::pyfloat::hypot, stub_hypot)]
fn corner_side() {
    let x: f64 = kani::any();
    let y: f64 = kani::any();
    kani::assume(x >= 0.0 && x <= 50.0 && y >= 0.0 && y <= crate::court::corner_length());
    kani::assume(is_three(x, y));
    let z = zone_of(x, y);
    assert!(z == Zone::LeftCorner3 || z == Zone::RightCorner3);
    assert_eq!(z == Zone::LeftCorner3, x < 25.0);
}
