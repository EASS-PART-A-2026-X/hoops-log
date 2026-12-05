# Common input domain

"Valid input" has to mean the same thing to every tool in the ladder (Hypothesis, Crossfuzz, CrossHair, Kani, Z3,
Lean). This file is that one definition. Where a value comes from the backend's own code, the source file is named:
if the Python changes, this file changes, and `reference/` is recorded again.

## Court points (`backend/app/court.py`)

- `x`: float, 0 <= x <= 50 (feet, across the court). `y`: float, 0 <= y <= 47 (baseline to half court).
- Out of range or not finite (NaN, inf) is **invalid input**, answered by validation, never by the geometry.
- Constants: hoop (25, 5.25); arc radius 23.75; corner distance 22.0; corner line length
  `5.25 + sqrt(23.75^2 - 22^2)`; restricted radius 4; lane half width 8; free-throw line y 19; top half width 8;
  elbow offset 14, elbow y from 13 to 25.
- Outputs: `zone` is one of 10 names (left/right corner 3, left/right wing 3, top 3, left/right elbow, mid range,
  paint, restricted area); `shot_type` is `2PT` or `3PT`. Standing exactly on the three-point line is a 2PT.
- Sampling for fuzzing: the whole rectangle uniformly, plus every line value, plus its two neighbouring floats
  (one ulp each side), plus points on the two circles at exact angles. `reference/court_golden.csv` is exactly this set.

## Shots (`backend/app/models.py`)

- `made`: bool. Python accepts coerced forms (`"yes"`, `"1"`, `1`); a Python test records it. **Decision needed
  (phase 3):** copy the coercion exactly, or change both sides and the test together. Default: copy exactly.
- `game_date`: ISO date `YYYY-MM-DD`, not too far ahead of today (`_not_too_far_ahead`). Defaults to today.
- `note`: text up to 200 characters.
- Text rule (`printable_text`): no lone surrogates, no U+FFFE or U+FFFF, no control characters except tab, newline,
  carriage return. Length counts Unicode code points, not bytes.
- Unknown JSON fields are a 422.

## Accounts (`backend/app/users.py`, `security.py`)

- `username`: 3 to 30 characters, letters, digits, `_` `.` `-`. Stored as typed; compared by
  `username_key` = NFKC then `casefold()`.
- `email`: a valid address; `password`: 10 to 128 characters; `password_confirm` must equal it; the password may
  not be the username or the email's local part.
- Passwords are stored as `scrypt$N$r$p$salt$key` (self-describing); login tokens are random, stored only as
  SHA-256 of the token. Both are portable: a hash made by one side must verify on the other.

## Requests

- A request sequence is a list of steps (`scenarios/*.json`): method, path, optional login name, JSON body or raw
  body. Sequences run against a **fresh database**. The checks compare, per step: status code, content type,
  `Retry-After`, and the body, with listed volatile fields masked (tokens, timestamps, and per-step extras such as
  the demo's relative dates).
- Never against port 8000 or real data.

## Known cross-language traps (answered in `VERIFICATION.md` as they are met)

1. **Unicode tables.** `unicodedata.category`, NFKC and `casefold` depend on the Unicode version of the Python in
   use (3.14). Rust's tables must be the same version, or the results can differ for rare characters. The fuzzer
   must sample outside ASCII on purpose (Hebrew, combining marks, full-width forms, emoji, surrogates).
2. **Error bodies.** 422 answers carry Pydantic's own messages, `ctx`, and the echoed `input`. Decision needed
   (phase 3): reproduce exactly (large, brittle) or pin only status code and error `loc`/`type`, and treat the
   message wording as a documented difference.
3. **Floats.** Python `float` and Rust `f64` are both IEEE-754 doubles; `hypot` and `sqrt` should agree on this
   platform but `hypot` is not guaranteed bit-identical across libms. The ulp-neighbour points exist to catch that.
4. **Time and randomness.** Dates, token values and salts: inject a clock and seeds. The demo shots come from
   `random.Random(7)` (`choices`, `uniform`/`gauss`-style draws, `randint`): to match them the Rust side must
   reproduce Python's Mersenne Twister AND the exact way each helper turns it into numbers. Decision needed
   (phase 3): port that exactly (tested against the golden list), or ship the 150 demo shots as fixed data
   generated once by the Python code. Default: fixed data, plus a test that the Python generator still equals it.
