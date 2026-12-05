"""Phase 1 gate: the Rust `hoops_core` and the Python backend give the same answers.

Ladder step 1 (property-based testing): Hypothesis draws inputs from the shared domain
(`rust/equiv/domain.md`), both implementations answer, any difference is a failure with a
shrunk counterexample. Run from rust/equiv/ with the backend on the path:

    PYTHONPATH=../../backend .venv/bin/python -m pytest tests -q

HYP_EXAMPLES sets how many inputs per property (default 20000; the CI-sized run is smaller).
"""

import csv
import math
import os
import sys
from pathlib import Path

import hoops_core_py as rs
from hypothesis import HealthCheck, given, settings
from hypothesis import strategies as st

from app import court
from app.models import printable_text as py_printable_text
from app.users import COMMON_PASSWORDS, USERNAME_PATTERN, username_key as py_username_key

EXAMPLES = int(os.getenv("HYP_EXAMPLES", "20000"))
PROFILE = settings(
    max_examples=EXAMPLES,
    deadline=None,
    derandomize=True,  # the same inputs every run: a gate must not flicker
    suppress_health_check=list(HealthCheck),
)

REFERENCE = Path(__file__).parent.parent / "reference"


def cps(s: str) -> list[int]:
    return [ord(c) for c in s]


def text_of(code_points: list[int]) -> str:
    return "".join(map(chr, code_points))


# --- the shared input domain -------------------------------------------------------------

EDGE_X = [
    court.HOOP_X, court.HOOP_X - court.CORNER_DISTANCE, court.HOOP_X + court.CORNER_DISTANCE,
    court.HOOP_X - court.LANE_HALF_WIDTH, court.HOOP_X + court.LANE_HALF_WIDTH,
    court.HOOP_X - court.ELBOW_MAX_OFFSET, court.HOOP_X + court.ELBOW_MAX_OFFSET, 0.0, 50.0,
]
EDGE_Y = [
    court.HOOP_Y, court.CORNER_LENGTH, court.FREE_THROW_LINE_Y, court.ELBOW_MIN_Y,
    court.ELBOW_MAX_Y, court.HOOP_Y + court.RESTRICTED_RADIUS, court.HOOP_Y + court.ARC_RADIUS,
    0.0, 47.0,
]


def near(values: list[float]) -> st.SearchStrategy[float]:
    """An edge value, or the float just below or above it."""
    return st.sampled_from(values).flatmap(
        lambda v: st.sampled_from([math.nextafter(v, -math.inf), v, math.nextafter(v, math.inf)])
    )


XS = st.one_of(st.floats(0, 50), near(EDGE_X), st.sampled_from([0.0, -0.0, 50.0]))


@st.composite
def circle_points(draw):
    """A point on (or one float away from) the arc or the restricted circle: pick a y, solve for x.

    Plain random floats almost never land on a circle, and that is the only place where the
    last bit of `hypot` changes the answer. (Found by planting that bug: the golden file caught
    it, uniform random draws did not.)"""
    radius = draw(st.sampled_from([court.ARC_RADIUS, court.RESTRICTED_RADIUS]))
    y = draw(st.one_of(st.integers(0, 376).map(lambda k: k / 8), st.floats(0, 47)))
    dy = y - court.HOOP_Y
    if abs(dy) > radius:
        return draw(st.tuples(XS, st.just(y)))
    dx = math.sqrt(radius * radius - dy * dy)
    x = court.HOOP_X + draw(st.sampled_from([-dx, dx]))
    x = draw(st.sampled_from([math.nextafter(x, -math.inf), x, math.nextafter(x, math.inf)]))
    return (x, y)


YS = st.one_of(st.floats(0, 47), near(EDGE_Y), st.sampled_from([0.0, -0.0, 47.0]))
POINTS = st.one_of(st.tuples(XS, YS), circle_points())
# outside the valid domain the backend never calls the geometry (validation answers first),
# but both sides must still agree: NaN, infinities and huge values included.
ANY_FLOAT = st.floats(allow_nan=True, allow_infinity=True)

# Unicode on purpose: ASCII, Hebrew, combining marks, full width, emoji, controls, every
# surrogate, the non-characters, and anything else in the code space.
CODE_POINTS = st.one_of(
    st.integers(0, 0x7F),
    st.integers(0x590, 0x5FF),
    st.integers(0x300, 0x36F),
    st.integers(0xFF00, 0xFFEF),
    st.integers(0x1F300, 0x1FAFF),
    st.integers(0xD800, 0xDFFF),
    st.sampled_from([0xFFFE, 0xFFFF, 0x09, 0x0A, 0x0D, 0x1C, 0x1F, 0x85, 0xA0, 0x2028, 0x3000, 0x1E9E, 0x130, 0xDF]),
    st.integers(0, 0x10FFFF),
)
TEXT = st.lists(CODE_POINTS, max_size=40)
ASCII_NAMEISH = st.text(alphabet="abcXYZ019_.- \t\n　é", max_size=34)


# --- court -----------------------------------------------------------------------------------


def test_golden_court_file_replays_on_rust():
    rows = list(csv.DictReader((REFERENCE / "court_golden.csv").open()))
    bad = [
        r for r in rows
        if (rs.zone_of(float(r["x"]), float(r["y"])), rs.shot_type_of(float(r["x"]), float(r["y"])))
        != (r["zone"], r["shot_type"])
    ]
    assert not bad, f"{len(bad)} of {len(rows)} golden points differ, first: {bad[0]}"


def test_corner_length_is_bit_identical():
    assert rs.corner_length() == court.CORNER_LENGTH


@PROFILE
@given(POINTS)
def test_court_in_domain(point):
    x, y = point
    assert rs.zone_of(x, y) == court.zone_of(x, y).value
    assert rs.shot_type_of(x, y) == court.shot_type_of(x, y).value
    assert rs.is_three(x, y) == court.is_three(x, y)


@PROFILE
@given(ANY_FLOAT, ANY_FLOAT)
def test_court_outside_domain(x, y):
    assert rs.zone_of(x, y) == court.zone_of(x, y).value
    assert rs.shot_type_of(x, y) == court.shot_type_of(x, y).value
    assert rs.is_three(x, y) == court.is_three(x, y)


# --- text and names ----------------------------------------------------------------------


def py_text_error(s: str):
    try:
        py_printable_text(s)
    except ValueError as e:
        return str(e)
    return None


@PROFILE
@given(TEXT)
def test_printable_text(code_points):
    assert rs.printable_text(code_points) == py_text_error(text_of(code_points))


@PROFILE
@given(TEXT)
def test_strip(code_points):
    assert rs.py_strip(code_points) == cps(text_of(code_points).strip())


@PROFILE
@given(TEXT)
def test_casefold(code_points):
    assert rs.casefold(code_points) == cps(text_of(code_points).casefold())


@PROFILE
@given(TEXT)
def test_username_key(code_points):
    assert rs.username_key(code_points) == cps(py_username_key(text_of(code_points)))


def py_valid_username(s: str):
    s = s.strip()
    return cps(s) if USERNAME_PATTERN.fullmatch(s) else None


@PROFILE
@given(st.one_of(TEXT, ASCII_NAMEISH.map(cps)))
def test_valid_username(code_points):
    assert rs.valid_username(code_points) == py_valid_username(text_of(code_points))


@PROFILE
@given(st.one_of(st.sampled_from(sorted(COMMON_PASSWORDS)).flatmap(
    lambda p: st.sampled_from([p, p.upper(), p.title(), p + " ", " " + p])), TEXT.map(text_of)))
def test_common_password(s):
    assert rs.is_common_password(cps(s)) == (s.casefold() in COMMON_PASSWORDS)


# --- hypot: the one place the two languages' libraries differ -----------------------------


@PROFILE
@given(ANY_FLOAT, ANY_FLOAT)
def test_hypot_is_bit_identical(a, b):
    got, want = rs.py_hypot(a, b), math.hypot(a, b)
    assert got == want or (math.isnan(got) and math.isnan(want)), (a, b, got, want)


# Strictly below the smallest normal float, so every draw is subnormal; mixed with a normal
# float and with tiny normals, because the subnormal branch rescales both arguments together.
SUBNORMAL = st.floats(min_value=5e-324, max_value=sys.float_info.min, exclude_max=True, allow_subnormal=True)
TINY = st.one_of(SUBNORMAL, st.floats(min_value=sys.float_info.min, max_value=1e-300), st.just(0.0))


@PROFILE
@given(SUBNORMAL, TINY)
def test_hypot_subnormals(a, b):
    assert rs.py_hypot(a, b) == math.hypot(a, b)
    assert rs.py_hypot(b, a) == math.hypot(b, a)


def test_hypot_smallest_subnormals():
    # the extreme corner, fixed: the smallest subnormal alone and with itself
    assert rs.py_hypot(5e-324, 5e-324) == math.hypot(5e-324, 5e-324) != 0.0
    assert rs.py_hypot(5e-324, 0.0) == math.hypot(5e-324, 0.0) == 5e-324


# --- every code point, one by one: pins the Unicode table versions of the Rust crates ---------


def test_every_code_point_agrees():
    """All 1,114,112 code points alone (and each after a combining mark, which exercises NFKC
    reordering). Hypothesis samples; this sweep covers the whole code space, so a crate on a
    different Unicode version than Python fails here, wherever the difference is."""
    for cp in range(0x110000):
        one = [cp]
        s = chr(cp)
        assert rs.printable_text(one) == py_text_error(s), hex(cp)
        assert rs.casefold(one) == cps(s.casefold()), hex(cp)
        assert rs.username_key(one) == cps(py_username_key(s)), hex(cp)
        assert rs.py_strip(one) == cps(s.strip()), hex(cp)
        marked = [0x301, cp]  # a combining mark first: NFKC may reorder or compose
        ms = text_of(marked)
        assert rs.printable_text(marked) == py_text_error(ms), hex(cp)
        assert rs.casefold(marked) == cps(ms.casefold()), hex(cp)
        assert rs.username_key(marked) == cps(py_username_key(ms)), hex(cp)
        assert rs.py_strip(marked) == cps(ms.strip()), hex(cp)
