//! NBA half-court geometry. Port of `backend/app/court.py`, line for line.
//!
//! Coordinates are feet. x runs 0-50 across the court, y runs 0-47 from the baseline
//! out to half court, and the hoop is at (25, 5.25).

pub const HOOP_X: f64 = 25.0;
pub const HOOP_Y: f64 = 5.25;
pub const ARC_RADIUS: f64 = 23.75;
pub const CORNER_DISTANCE: f64 = 22.0;
pub const RESTRICTED_RADIUS: f64 = 4.0;
pub const LANE_HALF_WIDTH: f64 = 8.0;
pub const FREE_THROW_LINE_Y: f64 = 19.0;
pub const TOP_HALF_WIDTH: f64 = 8.0;
pub const ELBOW_MAX_OFFSET: f64 = 14.0;
pub const ELBOW_MIN_Y: f64 = 13.0;
pub const ELBOW_MAX_Y: f64 = 25.0;

/// Where the straight corner line meets the arc: `HOOP_Y + sqrt(ARC^2 - CORNER^2)`.
/// Python computes `ARC_RADIUS**2`; both squares are exact in binary floating point.
pub fn corner_length() -> f64 {
    HOOP_Y + (ARC_RADIUS * ARC_RADIUS - CORNER_DISTANCE * CORNER_DISTANCE).sqrt()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShotType {
    Two,
    Three,
}

impl ShotType {
    pub fn as_str(self) -> &'static str {
        match self {
            ShotType::Two => "2PT",
            ShotType::Three => "3PT",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    LeftCorner3,
    LeftWing3,
    Top3,
    RightWing3,
    RightCorner3,
    LeftElbow,
    RightElbow,
    MidRange,
    Paint,
    RestrictedArea,
}

impl Zone {
    pub fn as_str(self) -> &'static str {
        match self {
            Zone::LeftCorner3 => "left_corner_3",
            Zone::LeftWing3 => "left_wing_3",
            Zone::Top3 => "top_3",
            Zone::RightWing3 => "right_wing_3",
            Zone::RightCorner3 => "right_corner_3",
            Zone::LeftElbow => "left_elbow",
            Zone::RightElbow => "right_elbow",
            Zone::MidRange => "mid_range",
            Zone::Paint => "paint",
            Zone::RestrictedArea => "restricted_area",
        }
    }
}

/// Strictly beyond the line: standing on the line is a 2-pointer.
pub fn is_three(x: f64, y: f64) -> bool {
    if y <= corner_length() {
        return (x - HOOP_X).abs() > CORNER_DISTANCE;
    }
    crate::pyfloat::hypot(x - HOOP_X, y - HOOP_Y) > ARC_RADIUS
}

pub fn shot_type_of(x: f64, y: f64) -> ShotType {
    if is_three(x, y) {
        ShotType::Three
    } else {
        ShotType::Two
    }
}

pub fn zone_of(x: f64, y: f64) -> Zone {
    let dx = x - HOOP_X;
    let left = dx < 0.0;
    if is_three(x, y) {
        if y <= corner_length() {
            return if left { Zone::LeftCorner3 } else { Zone::RightCorner3 };
        }
        if dx.abs() <= TOP_HALF_WIDTH {
            return Zone::Top3;
        }
        return if left { Zone::LeftWing3 } else { Zone::RightWing3 };
    }
    if crate::pyfloat::hypot(dx, y - HOOP_Y) <= RESTRICTED_RADIUS {
        return Zone::RestrictedArea;
    }
    if dx.abs() < LANE_HALF_WIDTH && y <= FREE_THROW_LINE_Y {
        return Zone::Paint;
    }
    if (LANE_HALF_WIDTH..=ELBOW_MAX_OFFSET).contains(&dx.abs())
        && (ELBOW_MIN_Y..=ELBOW_MAX_Y).contains(&y)
    {
        return if left { Zone::LeftElbow } else { Zone::RightElbow };
    }
    Zone::MidRange
}

#[cfg(test)]
mod corner_length_tests {
    use super::corner_length;

    /// The Kani harness `corner_rule` uses the constant 14.1977 instead of this `sqrt`: it must stay
    /// at or below the real value (so "y <= 14.1977" implies "y <= corner_length()") and close to it.
    #[test]
    fn corner_length_constant() {
        let real = corner_length();
        assert!(14.1977 <= real && real - 14.1977 < 1e-4, "{real}");
    }
}
