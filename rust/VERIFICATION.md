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
| `math.hypot` result is bit-identical | 20,000 draws of any float pair, plus 20,000 pairs of a subnormal with a subnormal, tiny or zero value (both orders) | evidence (sampled) |
| `printable_text`: same accept/refuse and same message, lone surrogates included | 20,000 draws over the whole code space, skewed to controls, surrogates, non-characters | evidence (sampled) |
| `str.strip()`, `casefold()`, `username_key` (NFKC then casefold), username rule, common-password check | 20,000 draws each, over the whole code space with Hebrew, combining marks, full width, emoji | evidence (sampled) |
| `printable_text`, `casefold`, `username_key`, `strip` agree on **every one of the 1,114,112 code points**, alone and after a combining mark | exhaustive sweep (`test_every_code_point_agrees`) | exhaustive for single code points (not for longer strings) |

### Differences found (and what was done)

1. **`hypot` differs in the last bit** between Python (`math.hypot` uses its own algorithm) and the system
   library Rust calls. At the exact edge of the three-point arc that decides the side of the line: 5 of the 14,773
   golden points were classified differently. Fix: `rust/core/src/pyfloat.rs`, a port of CPython 3.14's
   `vector_norm` (read from the CPython source, not from memory).
2. **Unicode version.** Python 3.14 uses Unicode 16.0. The newest `unicode-normalization` crate uses Unicode 18,
   which orders some combining marks differently (counterexample `[U+0300, U+05C8]`). Fix: pin
   `unicode-normalization = "=0.1.24"` (Unicode 16.0). `caseless` and `unicode-general-category` are 16.0 too (read from their sources) and all three are pinned with `=` in `Cargo.toml`; the full code-point sweep would fail if one of them were not.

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

## Phase 2: differential fuzzing (ladder step 2)

Setup, input rules and commands: `rust/equiv/fuzz/README.md`. Tools: Crossfuzz 0.0.2 (prebuilt release binary,
checksum checked) with its Python 0.0.3 and Rust 0.0.1 harnesses; `rust/equiv/seqfuzz.py` for HTTP conversations.

| Claim | Evidence | Level |
|---|---|---|
| `court`, `hypot` and `text` targets: Python and Rust give identical output on mutated inputs | three campaigns on the real code, 5 minutes each, in parallel, coverage-guided on both sides: 66,419 / 73,839 / 60,873 executions, 0 findings, 0 crashes, 0 timeouts (2026-12-05) | evidence (sampled; coverage-guided, not exhaustive) |
| The request-sequence fuzzer reports nothing for two identical servers | Python against Python, 400 random conversations, 16,400 steps compared, 0 differences | tests the fuzzer, not the Rust port (there is no Rust server yet) |

### Do the fuzzers really find bugs? (planted bugs, 2026-12-05)

- Rust `hypot` replaced by the system `hypot`: found by the `hypot` campaign and by the `court` campaign, each
  within 120 seconds, with no hint. **Not** found through the seed holding the exact failing point (see below).
- Unicode 18 normalization tables: found by the `text` campaign, 5 findings in 45 seconds.
- Sequence fuzzer, Python server B with left-wing shots reported as right-wing: found in the first conversation.
- Sequence fuzzer, server B whose login accepts any password: found in the first conversation (401 against 200).

### Things that went wrong on the way (and were fixed)

1. Crossfuzz does not compare its seed files as they are; it only mutates them. The planted `hypot` bug was
   therefore not caught through its seed, which the first plumbing check expected. Fuzzing found it by mutation.
2. The first random conversations never logged in (most answers 401), so they proved little. Each now starts with a
   valid sign-up, refers to "the last shot created" and uses mostly valid values.
3. A server left running by a failed start answered a later run and produced a false difference. The fuzzer now
   refuses a busy port and stops the whole process group of each server it starts.

4. The cold review of the fuzzer's own code found real gaps, now fixed: the spawned servers' output went to a pipe
   nobody read (a full pipe would hang a long run), the start-up wait did not notice a server that had died, the stop did
   not wait, the port-8000 refusal was a substring test, a missing login token was silently replaced in strict mode,
   `run_real.sh` hid failed campaigns, and the Python text twin copied the username rule instead of calling it.
   Each guard was tried on purpose (busy port, port 8000, missing arguments, a broken campaign gives exit 1).

### Limits

- The fuzzers' supply chain: the Crossfuzz binary, its PyPI harness and its crates.io harness are by one author, and
  the crate is new and little used. They run only on a developer machine, are pinned, and are not part of the app or CI.
- Fuzzing finds differences; it cannot show there are none. Mutation-based search is weak on exact boundaries (the
  circle generator in the Hypothesis tests is still the sharper tool for the arc).
- Even after the fixes about half of the random steps stop at login (answered 401): logged-out, failed or random
  tokens. Valid create/update/delete paths are exercised (for example 1,765 shot creations and 158 successful
  updates in the 400-conversation run) but the HTTP fuzzing is not deep.
- The comparison covers status, content type, `Retry-After` and body (tokens and timestamps masked). Chat and AI
  endpoints are only requested for their error answers; rate-limit behaviour is not fuzzed (limits are raised).
- The two decoders (Python `py/decode.py`, Rust `fuzz-targets/src/lib.rs`) must stay identical; a mismatch would show
  up as a false difference, not as a missed one.
