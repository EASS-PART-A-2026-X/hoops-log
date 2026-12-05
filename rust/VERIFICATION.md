# What has been verified, at which level, under which assumptions

Each claim names the rung of the ladder it reached. A test run is **evidence**, not proof: it can only show
differences, never their absence. Only the bounded and formal rungs (phases 4, 5, 8) give "for all inputs in
the bounds" statements, and those are not done yet.

## Phase 1: `hoops_core` against the Python backend (ladder step 1, property-based testing)

Reference: `backend/app/court.py`, `models.py` (`printable_text`), `users.py` (`username_key`, username rule,
common passwords). Rust: `rust/core`. Bridge: `rust/core-py` (PyO3). Tests: `rust/equiv/tests/test_core_equiv.py`
(Hypothesis, fixed seed) and `rust/core/tests/golden.rs`. Gate: `rust/equiv/run_gate.sh`.

| Claim | Evidence | Level |
|---|---|---|
| Zone and shot type of a court point are identical | 14,773 recorded points (all 10 zones, every line, one-float neighbours) replayed on both sides; plus 20,000 Hypothesis draws per property: uniform points, line values with neighbours, and points on the arc and restricted circles | evidence (sampled) |
| Same answers outside the valid range (NaN, infinities, huge values) | 20,000 draws | evidence (sampled) |
| `math.hypot` result is bit-identical | 20,000 draws of any float pair, plus 20,000 subnormal pairs | evidence (sampled) |
| `printable_text`: same accept/refuse and same message, lone surrogates included | 20,000 draws over the whole code space, skewed to controls, surrogates, non-characters | evidence (sampled) |
| `str.strip()`, `casefold()`, `username_key` (NFKC then casefold), username rule, common-password check | 20,000 draws each, over the whole code space with Hebrew, combining marks, full width, emoji | evidence (sampled) |

### Differences found (and what was done)

1. **`hypot` differs in the last bit** between Python (`math.hypot` uses its own algorithm) and the system
   library Rust calls. At the exact edge of the three-point arc that decides the side of the line: 5 of the 14,773
   golden points were classified differently. Fix: `rust/core/src/pyfloat.rs`, a port of CPython 3.14's
   `vector_norm` (read from the CPython source, not from memory).
2. **Unicode version.** Python 3.14 uses Unicode 16.0. The newest `unicode-normalization` crate uses Unicode 18,
   which orders some combining marks differently (counterexample `[U+0300, U+05C8]`). Fix: pin
   `unicode-normalization = "=0.1.24"` (Unicode 16.0). The other two Unicode crates are 16.0 too.

### Do the tests really fail when the code is wrong? (planted bugs, run once, 2026-12-05)

- Using the system `hypot` again: caught by the golden file; **not** caught by uniform random draws (20,000
  examples passed). After adding the circle generator it is caught, with the shrunk point `(4.4318966601195795, 17.125)`.
- Using the Unicode 18 tables: caught within seconds.

### Assumptions and limits

- The comparison runs in one process on this machine's CPython 3.14.x and its `fma`; another Python build or a
  CPU without exact `fma` could give different `hypot` values on either side.
- `casefold` and NFKC are sampled, not proven; rare characters could still differ. Unicode table versions are
  pinned by hand: a Python or crate upgrade must re-run this gate.
- A JSON body with a lone surrogate (`"\ud800"`) cannot be parsed by Rust's `serde_json`; the Python server
  answers 422 with the text rule's message. The HTTP layer (phase 3) has to handle that on purpose.
- Not covered yet: chart SVG numbers, token and password hashing, dates, the HTTP layer.
