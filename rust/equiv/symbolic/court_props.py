"""CrossHair contracts for backend/app/court.py (ladder step 3: symbolic checking).

Run from backend/:  uv run --with crosshair-tool crosshair check --per_condition_timeout=90 ../rust/equiv/symbolic/court_props.py
CrossHair searches for an input that breaks a postcondition; "no counterexample" is a bounded
result, not a proof (see rust/VERIFICATION.md).
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "backend"))
from app.court import Zone, ShotType, is_three, shot_type_of, zone_of  # noqa: E402

THREE_ZONES = {Zone.LEFT_CORNER_3, Zone.LEFT_WING_3, Zone.TOP_3, Zone.RIGHT_WING_3, Zone.RIGHT_CORNER_3}

def _ok(x: float, y: float) -> bool:
    return 0.0 <= x <= 50.0 and 0.0 <= y <= 47.0


def three_matches_zone(x: float, y: float) -> bool:
    """Mostly restates the code (zone_of branches on is_three): a regression guard, not an independent check.

    pre: _ok(x, y)
    post: _
    """
    return (zone_of(x, y) in THREE_ZONES) == is_three(x, y)


def shot_type_matches(x: float, y: float) -> bool:
    """Same: restates shot_type_of.

    pre: _ok(x, y)
    post: _
    """
    return (shot_type_of(x, y) == ShotType.THREE) == is_three(x, y)


def zone_is_total(x: float, y: float) -> Zone:
    """Weak by design: shows zone_of does not raise inside the court.

    pre: _ok(x, y)
    post: _ in list(Zone)
    """
    return zone_of(x, y)


def far_left_is_left_side(x: float, y: float) -> Zone:
    """pre: _ok(x, y) and x < 2.9 and y < 10.0
    post: _ == Zone.LEFT_CORNER_3
    """
    return zone_of(x, y)
