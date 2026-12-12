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
import os
import re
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
# Built from the real enum, so a zone added to court.py cannot silently drop out of the proof;
# court.rs must name exactly the same zones (checked here, otherwise the script stops).
ZONES = [z.value for z in pycourt.Zone]
_RS_ZONES = re.findall(r'Zone::\w+ => "(\w+)"', (ROOT / "rust/core/src/court.rs").read_text())
assert sorted(ZONES) == sorted(_RS_ZONES), f"zone lists differ: {sorted(ZONES)} vs {sorted(_RS_ZONES)}"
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
    # `**2` on a float is pow(x, 2); for 23.75 and 22.0 it is exact (checked: the value is compared with the
    # module's own CORNER_LENGTH in fidelity()).
    sq = lambda v: fpMul(RNE(), v, v)  # noqa: E731
    return fpAdd(RNE(), HOOP_Y, fpSqrt(RNE(), sub(sq(ARC), sq(CORNER))))


def rs_corner_length():
    # HOOP_Y + (ARC_RADIUS * ARC_RADIUS - CORNER_DISTANCE * CORNER_DISTANCE).sqrt()
    return fpAdd(RNE(), HOOP_Y, fpSqrt(RNE(), sub(fpMul(RNE(), ARC, ARC), fpMul(RNE(), CORNER, CORNER))))


PY_CL, RS_CL = py_corner_length(), rs_corner_length()  # built once, shared by every query


def py_is_three(x, y, hyp):
    # if y <= CORNER_LENGTH: return abs(x - HOOP_X) > CORNER_DISTANCE
    # return hypot(x - HOOP_X, y - HOOP_Y) > ARC_RADIUS
    return z3.If(fpLEQ(y, PY_CL), fpGT(fpAbs(sub(x, HOOP_X)), CORNER), fpGT(hyp(sub(x, HOOP_X), sub(y, HOOP_Y)), ARC))


def py_zone_of(x, y, hyp):
    dx = sub(x, HOOP_X)
    left = fpLT(dx, c(0.0))
    absdx = fpAbs(dx)
    elbow = z3.And(fpLEQ(LANE, absdx), fpLEQ(absdx, ELBOW_MAX_OFF), fpLEQ(ELBOW_MIN_Y, y), fpLEQ(y, ELBOW_MAX_Y))
    return z3.If(py_is_three(x, y, hyp),
        z3.If(fpLEQ(y, PY_CL),
            z3.If(left, Z["left_corner_3"], Z["right_corner_3"]),
            z3.If(fpLEQ(absdx, TOP_HALF), Z["top_3"], z3.If(left, Z["left_wing_3"], Z["right_wing_3"]))),
        z3.If(fpLEQ(hyp(dx, sub(y, HOOP_Y)), RESTRICTED), Z["restricted_area"],
        z3.If(z3.And(fpLT(absdx, LANE), fpLEQ(y, FT_LINE)), Z["paint"],
        z3.If(elbow, z3.If(left, Z["left_elbow"], Z["right_elbow"]), Z["mid_range"]))))


# ---------------------------------------------------------------- Rust court.rs, as written
MUTANTS = ["corner_ge", "cl_lt", "top_lt", "restricted_lt", "paint_le", "ft_lt", "elbow_x_lt", "elbow_ymax_lt",
           "corners_swapped"]


def rs_contains(lo, hi, v, strict_hi=False):
    # RangeInclusive<f64>::contains: lo <= v && v <= hi (partial_cmp based, false for NaN)
    return z3.And(fpLEQ(lo, v), fpLT(v, hi) if strict_hi else fpLEQ(v, hi))


def rs_is_three(x, y, hyp, mut=None):
    le = fpLT if mut == "cl_lt" else fpLEQ  # mutant: `y <= corner_length()` becomes `<`
    corner = (z3.fpGEQ if mut == "corner_ge" else fpGT)(fpAbs(sub(x, HOOP_X)), CORNER)
    arc = fpGT(hyp(sub(x, HOOP_X), sub(y, HOOP_Y)), ARC)
    return z3.If(le(y, RS_CL), corner, arc)


def rs_zone_of(x, y, hyp, mut=None):
    le = fpLT if mut == "cl_lt" else fpLEQ
    dx = sub(x, HOOP_X)
    left = fpLT(dx, c(0.0))
    absdx = fpAbs(dx)
    paint_x = fpLEQ(absdx, LANE) if mut == "paint_le" else fpLT(absdx, LANE)
    ft = fpLT(y, FT_LINE) if mut == "ft_lt" else fpLEQ(y, FT_LINE)
    restricted = (fpLT if mut == "restricted_lt" else fpLEQ)(hyp(dx, sub(y, HOOP_Y)), RESTRICTED)
    elbow_x = rs_contains(LANE, ELBOW_MAX_OFF, absdx, strict_hi=(mut == "elbow_x_lt"))
    elbow_y = rs_contains(ELBOW_MIN_Y, ELBOW_MAX_Y, y, strict_hi=(mut == "elbow_ymax_lt"))
    inner = z3.If(restricted, Z["restricted_area"],
            z3.If(z3.And(paint_x, ft), Z["paint"],
            z3.If(z3.And(elbow_x, elbow_y), z3.If(left, Z["left_elbow"], Z["right_elbow"]), Z["mid_range"])))
    corner_zone = z3.If(left, Z["left_corner_3"], Z["right_corner_3"])
    if mut == "corners_swapped":
        corner_zone = z3.If(left, Z["right_corner_3"], Z["left_corner_3"])
    top = fpLT(absdx, TOP_HALF) if mut == "top_lt" else fpLEQ(absdx, TOP_HALF)
    three_zone = z3.If(le(y, RS_CL), corner_zone,
                 z3.If(top, Z["top_3"], z3.If(left, Z["left_wing_3"], Z["right_wing_3"])))
    return z3.If(rs_is_three(x, y, hyp, mut), three_zone, inner)


# ---------------------------------------------------------------- queries
def differ(x, y, hyp, mut=None):
    """Zone differs, or the shot type (`shot_type_of` is `THREE if is_three else TWO`) differs. The second
    part follows from the first on paper; it is kept so that the claim about the shot type is a query too."""
    return z3.Or(py_zone_of(x, y, hyp) != rs_zone_of(x, y, hyp, mut),
                 py_is_three(x, y, hyp) != rs_is_three(x, y, hyp, mut))


TIMEOUT_MS = int(os.environ.get("Z3_TIMEOUT_MS", "120000"))  # the real queries take under a second


def solve(domain: str, mut=None):
    x, y = z3.FP("x", F), z3.FP("y", F)
    s = z3.Solver()
    s.set("timeout", TIMEOUT_MS)
    if domain == "court":  # the app's input box, backend/app/models.py CourtX/CourtY (NaN fails the comparisons)
        s.add(fpLEQ(c(0.0), x), fpLEQ(x, c(50.0)), fpLEQ(c(0.0), y), fpLEQ(y, c(47.0)))
    elif domain != "all":
        raise ValueError(domain)
    s.add(differ(x, y, HYP, mut))
    t = time.time()
    r = s.check()
    m = s.model() if r == z3.sat else None
    if r == z3.unknown:
        print(f"   Z3 gave up ({s.reason_unknown()}) after {time.time() - t:.0f}s; raise Z3_TIMEOUT_MS to wait longer")
    return r, m, time.time() - t


def as_float(v):
    bits = z3.simplify(z3.fpToIEEEBV(v)).as_long()
    return struct.unpack(">d", struct.pack(">Q", bits))[0]


def folded(expr, what):
    """simplify() must reduce a fully concrete term to a constant; if it does not, say so instead of guessing."""
    r = z3.simplify(expr)
    if not (z3.is_int_value(r) or z3.is_true(r) or z3.is_false(r)):
        raise RuntimeError(f"{what}: Z3 did not fold a concrete term to a constant: {r}")
    return r


def golden_rows():
    with (ROOT / "rust/equiv/reference/court_golden.csv").open() as f:
        return list(csv.DictReader(f))


def concrete(rows, zone_fn, three_fn):
    """Evaluate one encoding on concrete points, with the REAL math.hypot value plugged in. Returns the rows
    where it differs from the recorded zone and shot type."""
    import math

    def hyp_real(a, b):
        return FPVal(math.hypot(as_float(a), as_float(b)), F)

    bad = []
    for r in rows:
        x, y = c(float(r["x"])), c(float(r["y"]))
        got = folded(zone_fn(x, y, hyp_real), "zone").as_long()
        three = z3.is_true(folded(three_fn(x, y, hyp_real), "shot type"))
        if got != ZONES.index(r["zone"]) or three != (r["shot_type"] == "3PT"):
            bad.append(r)
    return bad


def fidelity():
    """Do the encodings reproduce the REAL code, and do the golden points reach the boundaries that matter?"""
    import math

    assert z3.simplify(PY_CL) == z3.simplify(RS_CL) == c(pycourt.CORNER_LENGTH), "corner length differs"
    rows = golden_rows()
    bad_py = concrete(rows, py_zone_of, py_is_three)
    bad_rs = concrete(rows, rs_zone_of, rs_is_three)
    for r in (bad_py + bad_rs)[:5]:
        print("  MISMATCH", r)
    near = lambda f, tol=1e-6: sum(  # noqa: E731
        1 for r in rows if abs(f(float(r["x"]), float(r["y"]))) <= tol)
    reach = {
        "arc (hypot = 23.75, y above the corner line)": near(
            lambda x, y: math.hypot(x - 25, y - 5.25) - 23.75 if y > pycourt.CORNER_LENGTH else 1),
        "corner line (|x-25| = 22, y at most the corner length)": near(
            lambda x, y: abs(x - 25) - 22 if y <= pycourt.CORNER_LENGTH else 1),
        "restricted circle (hypot = 4)": near(lambda x, y: math.hypot(x - 25, y - 5.25) - 4),
        "lane edge (|x-25| = 8)": near(lambda x, y: abs(x - 25) - 8),
        "free-throw line (y = 19)": near(lambda x, y: y - 19),
        "elbow edge (|x-25| = 14)": near(lambda x, y: abs(x - 25) - 14),
        "elbow y = 13 or 25": near(lambda x, y: min(abs(y - 13), abs(y - 25))),
        "corner length (y = 14.1977..)": near(lambda x, y: y - pycourt.CORNER_LENGTH),
    }
    return rows, bad_py, bad_rs, reach


def main():
    ok = True
    print("== 1. encodings reproduce the real code (golden points, real hypot plugged in)")
    rows, bad_py, bad_rs, reach = fidelity()
    print(f"   {len(rows) - len(bad_py)}/{len(rows)} golden points right for the Python encoding, "
          f"{len(rows) - len(bad_rs)}/{len(rows)} for the Rust encoding")
    ok &= not bad_py and not bad_rs
    print("   golden points within 1e-6 of each boundary (each must be above 0, else the check is blind there):")
    for name, n in reach.items():
        print(f"     {n:6d}  {name}")
        ok &= n > 0
    print("== 2. relational queries (hypot shared and uninterpreted): want unsat")
    for dom in ("court", "all"):
        r, _, dt = solve(dom)
        print(f"   domain={dom:5s}: {r} ({dt:.1f}s)")
        ok &= r == z3.unsat
    print("== 3. planted mutants of the Rust encoding: Z3 must find each (sat); the golden points should catch it too")
    for mut in MUTANTS:
        r, m, dt = solve("court", mut)
        if r == z3.sat:
            x = as_float(m.eval(z3.FP("x", F), model_completion=True))
            y = as_float(m.eval(z3.FP("y", F), model_completion=True))
            print(f"   {mut:16s}: sat, e.g. x={x!r} y={y!r} ({dt:.1f}s)")
        else:
            print(f"   {mut:16s}: {r}  <-- NOT FOUND")
            ok = False
        # the same mutant checked against the recorded real answers (a mutant the golden set misses = blind spot)
        n_bad = len(concrete(rows, lambda x, y, h, mut=mut: rs_zone_of(x, y, h, mut),
                             lambda x, y, h, mut=mut: rs_is_three(x, y, h, mut)))
        print(f"   {'':16s}  golden points that disagree with the mutant: {n_bad}")
        ok &= n_bad > 0
    print("OK" if ok else "FAILED")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
