"""Phase 5 (ladder step 5): Z3 relational check of the Python court against the Rust court.

Both `backend/app/court.py` and `rust/core/src/court.rs` are written out below as formulas over IEEE-754
binary64 (Z3's floating-point theory, round-to-nearest-even, so every `x - 25.0` rounds exactly as the real
code does). Each encoding follows ITS OWN source, line by line, in the source's own style (Python chained
comparisons, Rust `RangeInclusive::contains`). Then Z3 is asked: is there a point (x, y) where the zone or
the shot type differs? `unsat` means no such point exists in the stated domain.

ASSUMPTION (the one thing not proved here): `hypot` is an uninterpreted function, the SAME on both sides.
Rust's `pyfloat::hypot` is a port of CPython's; that they are bit-identical is evidence from phases 1 and 2
(Hypothesis, Crossfuzz), not a result of this script. Z3 cannot reason through the real algorithm.

Run:  rust/equiv/.venv/bin/python rust/equiv/relational/court_z3.py   (or `uv run --with z3-solver`)
Exit code 0 only if: the encodings reproduce the real code on the golden points, the real queries are unsat,
and every planted mutant is found (sat).
"""

import csv
import struct
import sys
import time
from pathlib import Path

import z3
from z3 import FPVal, Float64, RNE, fpAbs, fpAdd, fpGT, fpLEQ, fpLT, fpMul, fpSqrt, fpSub

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "backend"))
from app import court as pycourt  # noqa: E402  (only for the golden check and one constant)

F = Float64()
ZONES = ["left_corner_3", "left_wing_3", "top_3", "right_wing_3", "right_corner_3",
         "left_elbow", "right_elbow", "mid_range", "paint", "restricted_area"]
Z = {name: z3.IntVal(i) for i, name in enumerate(ZONES)}


def c(v: float):
    return FPVal(v, F)


# constants: the literals of the two sources (identical numbers, written once each)
HOOP_X, HOOP_Y, ARC, CORNER = c(25.0), c(5.25), c(23.75), c(22.0)
RESTRICTED, LANE, FT_LINE, TOP_HALF = c(4.0), c(8.0), c(19.0), c(8.0)
ELBOW_MAX_OFF, ELBOW_MIN_Y, ELBOW_MAX_Y = c(14.0), c(13.0), c(25.0)

HYP = z3.Function("hypot", F, F, F)  # the shared assumption


def sub(a, b):
    return fpSub(RNE(), a, b)


# ---------------------------------------------------------------- Python court.py, as written
def py_corner_length():
    # CORNER_LENGTH = HOOP_Y + sqrt(ARC_RADIUS**2 - CORNER_DISTANCE**2)
    # `**2` on a float is pow(x, 2); for 23.75 and 22.0 it is exact, and the code's own value is read back
    # from the module below (checked equal to this formula).
    sq = lambda v: fpMul(RNE(), v, v)  # noqa: E731
    return fpAdd(RNE(), HOOP_Y, fpSqrt(RNE(), sub(sq(ARC), sq(CORNER))))


def py_is_three(x, y, hyp, cl):
    # if y <= CORNER_LENGTH: return abs(x - HOOP_X) > CORNER_DISTANCE
    # return hypot(x - HOOP_X, y - HOOP_Y) > ARC_RADIUS
    return z3.If(fpLEQ(y, cl), fpGT(fpAbs(sub(x, HOOP_X)), CORNER), fpGT(hyp(sub(x, HOOP_X), sub(y, HOOP_Y)), ARC))


def py_zone_of(x, y, hyp, cl):
    dx = sub(x, HOOP_X)
    left = fpLT(dx, c(0.0))
    three = py_is_three(x, y, hyp, cl)
    absdx = fpAbs(dx)
    elbow = z3.And(fpLEQ(LANE, absdx), fpLEQ(absdx, ELBOW_MAX_OFF), fpLEQ(ELBOW_MIN_Y, y), fpLEQ(y, ELBOW_MAX_Y))
    return z3.If(three,
        z3.If(fpLEQ(y, cl),
            z3.If(left, Z["left_corner_3"], Z["right_corner_3"]),
            z3.If(fpLEQ(absdx, TOP_HALF), Z["top_3"], z3.If(left, Z["left_wing_3"], Z["right_wing_3"]))),
        z3.If(fpLEQ(hyp(dx, sub(y, HOOP_Y)), RESTRICTED), Z["restricted_area"],
        z3.If(z3.And(fpLT(absdx, LANE), fpLEQ(y, FT_LINE)), Z["paint"],
        z3.If(elbow, z3.If(left, Z["left_elbow"], Z["right_elbow"]), Z["mid_range"]))))


def py_shot_is_three(x, y, hyp, cl):
    return py_is_three(x, y, hyp, cl)  # shot_type_of: THREE if is_three(x, y) else TWO


# ---------------------------------------------------------------- Rust court.rs, as written
def rs_corner_length():
    # HOOP_Y + (ARC_RADIUS * ARC_RADIUS - CORNER_DISTANCE * CORNER_DISTANCE).sqrt()
    return fpAdd(RNE(), HOOP_Y, fpSqrt(RNE(), sub(fpMul(RNE(), ARC, ARC), fpMul(RNE(), CORNER, CORNER))))


def rs_contains(lo, hi, v):
    # RangeInclusive<f64>::contains: lo <= v && v <= hi (partial_cmp based, false for NaN)
    return z3.And(fpLEQ(lo, v), fpLEQ(v, hi))


def rs_is_three(x, y, hyp, mut=None):
    cl = rs_corner_length()
    corner = fpGT(fpAbs(sub(x, HOOP_X)), CORNER)
    if mut == "corner_ge":
        corner = z3.fpGEQ(fpAbs(sub(x, HOOP_X)), CORNER)
    arc = fpGT(hyp(sub(x, HOOP_X), sub(y, HOOP_Y)), ARC)
    return z3.If(fpLEQ(y, cl), corner, arc)


def rs_zone_of(x, y, hyp, mut=None):
    cl = rs_corner_length()
    dx = sub(x, HOOP_X)
    left = fpLT(dx, c(0.0))
    absdx = fpAbs(dx)
    paint_x = fpLT(absdx, LANE) if mut != "paint_le" else fpLEQ(absdx, LANE)
    inner = z3.If(fpLEQ(hyp(dx, sub(y, HOOP_Y)), RESTRICTED), Z["restricted_area"],
            z3.If(z3.And(paint_x, fpLEQ(y, FT_LINE)), Z["paint"],
            z3.If(z3.And(rs_contains(LANE, ELBOW_MAX_OFF, absdx), rs_contains(ELBOW_MIN_Y, ELBOW_MAX_Y, y)),
                  z3.If(left, Z["left_elbow"], Z["right_elbow"]), Z["mid_range"])))
    corner_zone = z3.If(left, Z["left_corner_3"], Z["right_corner_3"])
    if mut == "corners_swapped":
        corner_zone = z3.If(left, Z["right_corner_3"], Z["left_corner_3"])
    three_zone = z3.If(fpLEQ(y, cl), corner_zone,
                 z3.If(fpLEQ(absdx, TOP_HALF), Z["top_3"], z3.If(left, Z["left_wing_3"], Z["right_wing_3"])))
    return z3.If(rs_is_three(x, y, hyp, mut), three_zone, inner)


def rs_shot_is_three(x, y, hyp, mut=None):
    return rs_is_three(x, y, hyp, mut)


# ---------------------------------------------------------------- queries
def differ(x, y, hyp, mut=None):
    cl = py_corner_length()
    return z3.Or(py_zone_of(x, y, hyp, cl) != rs_zone_of(x, y, hyp, mut),
                 py_shot_is_three(x, y, hyp, cl) != rs_shot_is_three(x, y, hyp, mut))


def solve(domain: str, mut=None, timeout_ms=600_000):
    x, y = z3.FP("x", F), z3.FP("y", F)
    s = z3.Solver()
    s.set("timeout", timeout_ms)
    if domain == "court":  # the input box of the app: 0..50 by 0..47 (NaN fails the comparisons)
        s.add(fpLEQ(c(0.0), x), fpLEQ(x, c(50.0)), fpLEQ(c(0.0), y), fpLEQ(y, c(47.0)))
    elif domain != "all":
        raise ValueError(domain)
    s.add(differ(x, y, HYP, mut))
    t = time.time()
    r = s.check()
    m = s.model() if r == z3.sat else None
    return r, m, time.time() - t


def as_float(v):
    bits = z3.simplify(z3.fpToIEEEBV(v)).as_long()
    return struct.unpack(">d", struct.pack(">Q", bits))[0]


def fidelity(n_max=None):
    """Does each encoding reproduce the REAL code? Evaluate with the real hypot value plugged in."""
    import math

    def hyp_real(a, b):
        return FPVal(math.hypot(as_float(a), as_float(b)), F)

    cl_py = py_corner_length()
    assert z3.simplify(cl_py) == z3.simplify(rs_corner_length()) == c(pycourt.CORNER_LENGTH), "corner length differs"
    rows = list(csv.DictReader((ROOT / "rust/equiv/reference/court_golden.csv").open()))
    if n_max:
        rows = rows[:n_max]
    bad = 0
    for r in rows:
        xf, yf = float(r["x"]), float(r["y"])
        x, y = c(xf), c(yf)
        want = ZONES.index(r["zone"])
        got_py = z3.simplify(py_zone_of(x, y, hyp_real, cl_py)).as_long()
        got_rs = z3.simplify(rs_zone_of(x, y, hyp_real)).as_long()
        three = z3.is_true(z3.simplify(py_shot_is_three(x, y, hyp_real, cl_py)))
        if got_py != want or got_rs != want or three != (r["shot_type"] == "3PT"):
            bad += 1
            if bad <= 5:
                print("  MISMATCH", r, got_py, got_rs, three)
    return len(rows), bad


def main():
    ok = True
    print("== 1. encodings reproduce the real code (golden points, real hypot plugged in)")
    n, bad = fidelity()
    print(f"   {n - bad}/{n} golden points: both encodings give the recorded zone and shot type")
    ok &= bad == 0
    print("== 2. relational queries (hypot shared and uninterpreted): want unsat")
    for dom in ("court", "all"):
        r, _, dt = solve(dom)
        print(f"   domain={dom:5s}: {r} ({dt:.1f}s)")
        ok &= r == z3.unsat
    print("== 3. planted mutants of the Rust encoding: want sat (the query can fail)")
    for mut in ("corner_ge", "paint_le", "corners_swapped"):
        r, m, dt = solve("court", mut)
        if r == z3.sat:
            x = as_float(m.eval(z3.FP("x", F), model_completion=True))
            y = as_float(m.eval(z3.FP("y", F), model_completion=True))
            print(f"   {mut}: sat, e.g. x={x!r} y={y!r} ({dt:.1f}s)")
        else:
            print(f"   {mut}: {r}  <-- NOT FOUND")
            ok = False
    print("OK" if ok else "FAILED")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
