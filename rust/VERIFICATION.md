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
- The comparison covers status, content type, `Retry-After` and body (tokens and timestamps masked). In this phase
  the chat and AI endpoints were only requested for their error answers; rate-limit behaviour is not fuzzed (limits
  are raised).
- The two decoders (Python `py/decode.py`, Rust `fuzz-targets/src/lib.rs`) must stay identical; a mismatch would show
  up as a false difference, not as a missed one.

## Phase 3: the Rust server (`hoops_server`) against the Python backend

Server, settings, safety rules and the list of known differences: `rust/server/README.md`. Gate:
`rust/equiv/run_server_gate.sh` (build, Rust tests, demo-data check, the golden scenario against the Rust server,
then random conversations Python against Rust). Pieces that were first made and tested in the pure `hoops_core`
crate, each against the real Python library with Hypothesis (`rust/equiv/tests/`):

| Claim | Evidence | Level |
|---|---|---|
| `pyjson` reads JSON exactly as `json.loads`: same value, or the same error message and character position (including `NaN`, lone surrogates, repeated keys, big integers, Python 3.14's trailing-comma errors) | `test_pyjson_equiv.py`: valid, broken and random JSON-looking text; the scanner was ported from the CPython 3.14 source (`_json.c`) after a first version from memory failed; also the 4,300-digit integer rule; documents nested deeper than 5,000 levels are refused (Python accepts about 65,000) | evidence (sampled) |
| Float, bool, date, integer-in-text and note checks give the same value or the same pydantic error type as the real models | `test_validate_equiv.py`: 8 properties, JSON documents plus number-like, bool-like and date-like text | evidence (sampled), with the exceptions below |
| Email check is a subset of `EmailStr` | same file, email-like text | evidence (sampled), documented subset |
| `repr` of a float is Python's `repr` (so `json.dumps`) | same file | evidence (sampled) |
| The Rust server answers the golden scenario like the Python backend | 49 of 49 steps (validation errors compared by type and location) | evidence (49 requests) |
| Random conversations give the same answers on both servers | 400 conversations, **16,400 steps, 0 differences** (seed 11, 18 minutes, before the new request kinds below); then 100 conversations (4,100 steps) with them; the chat routes are left out | evidence (sampled) |
| Demo shots equal the Python generator's | `make_demo_data.py --check` (the Rust side serves the 150 shots as fixed data) | exact for the fixed seed |

### Planted bugs in the Rust server (2026-12-05)

Anyone can read anyone's shot: found in the first conversation. The word `yes` no longer means true: found in the 23rd
conversation (the fuzzer needs to draw that word). The JSON `null` body, found by the very first Python-against-Rust
run, was a real difference (FastAPI treats it as a missing body) and is fixed.

### What the work found

1. **Correction to phase 1.** The username rule was checked against Python's `str.strip()`, but the API strips with
   pydantic's `str_strip_whitespace`, which does not remove U+001C..U+001F (and Rust's trim differs from Python's
   there too). The phase 1 claim is true for `str.strip()`, not for the real request path. The server uses
   `validate::pydantic_strip`; the note rule test now compares with the real model.
2. Pydantic reads booleans and dates in ways the docs do not say (a float `2.0` is `bool_parsing`, `0.5` is
   `bool_type`; `"2026-01-01_00:00"` is a date; numbers above 20 billion are milliseconds; underscores inside number
   strings). All of it was found by probing and then checked by Hypothesis.
3. FastAPI reads a body before it checks the login, treats JSON `null` as no body, and answers 204 with the
   content type of JSON; all copied.

### Found by the review of the Rust server (cold review of the server code, then a verifier who also read the core crate)

Fixed, each with a test: the trailing-slash redirect lost the query string; two PATCHes could undo each other (read, change
and write now happen under one lock, and a test pauses between the read and the write: it fails every time on the old split-lock
code and passes every time on the new); a panicking request could poison a lock and break every later one; the rate limiter's
cleanup was quadratic and had no tests; the database-address guard now also refuses other capitals, `file:` addresses and a
link that leads to `app.db`; and four things the verifier found by reading closely:

1. **A request could hang the server.** Reading a JSON object looked up each key by scanning all earlier keys: a 3.9 MB body of
   300,000 keys kept a thread at full CPU for minutes, and it needs no login. Now a dictionary index: the same body takes 0.6 s
   (a test builds it).
2. **Integers of more than 4,300 digits.** Python's `json.loads` raises ValueError for them (FastAPI answers 400); Rust accepted them.
   Fixed, and tested up to 5,000 digits.
3. **The gate script could not fail** (`| tail` hid the exit code of the checkers). It now writes each checker's output to a file and
   fails on any difference; checked by planting a difference (exit 1, "GATE FAILED").
4. **Deep nesting.** Python accepts about 65,000 levels; the first Rust limit was 900 and the fuzzer's new 950-level request found the
   difference at once. Matching Python needs about 100 MB of stack per request (about 1.5 KB a level), which a 130-byte request could
   trigger, so the limit is 5,000 levels on 64 MB thread stacks, and the difference is documented.

The fuzzer also learned new requests it had never sent (duplicate keys, 4,300-digit numbers, 950-level nesting, slash redirects with a
query, odd `limit` values) and refuses to start a stale binary; after these fixes 250 conversations with them (seed 31, the one that found the nesting difference: 100 conversations, 4,100 steps;
seed 41: 150 conversations, 6,150 steps) showed no difference.

### Limits

- Not copied (listed in `rust/server/README.md`): `/docs`, IDNA email domains,
  fractional negative timestamps, one integer quirk (`0-0`), UTF-16 JSON, the exact nesting depth.
- Rate limits were raised for the fuzz runs; the limiter code is a port but its timing is not compared.
- The conversations are random and about half of the steps stop at login (401); passwords are hashed with the
  real parameters, which is why a long run takes minutes.
- Comparison is by status, content type, `Retry-After` and body; response headers other than those are not compared.

## Phase 3, chat slice (2026-12-08)

| Claim | Evidence | Level |
|---|---|---|
| The chat request gives the same errors (type, place, message) and the same JSON for the AI service; the AI answer is accepted or refused alike | `test_chat_equiv.py`, 20,000 examples each | evidence (sampled) |
| An email address gets the same verdict and the same refusal reason | `test_validate_equiv.py` on the characters and shapes its generators draw (40,000 examples); inputs outside them are not covered, and the known exceptions are in `server/README.md` | evidence (sampled) |
| Random conversations with chat give the same answers on both servers | 400 conversations (16,400 steps, seed 11) and 100 (seed 5), 0 differences; the AI service is the e2e suite's fake one | evidence (sampled) |
| The fuzzer can see a chat difference | a backend that never saves the history is found in the 5th conversation | planted bug |

Found by the cold review, each fix with a test that fails without it: redirects were followed (the service token could
reach another host), the status check could take 8 s, an unknown host answered 502 instead of 503, a Start over during
the save could bring the chat back, the two history lines were not saved in one transaction.

Found while fixing: the equivalence environment installed newer pydantic and email-validator than the backend runs
(now pinned to `backend/uv.lock`); an address over 254 bytes was accepted; and, at 20,000 examples, number text with
both spaces and `_`, ties when printing a float, the message for an infinite date, and a huge negative float as a count.

Not shown: a run against a real model.

## Phase 4: symbolic and bounded checks (ladder steps 3 and 4, 2026-12-10)

Gate: `rust/equiv/run_symbolic.sh` (exits non-zero unless CrossHair finds nothing and every Kani harness prints SUCCESSFUL).
Planted bugs: `rust/equiv/run_planted.sh` (each mutant of `court.rs` must make its harness fail).

| Claim | Tool and where | Level |
|---|---|---|
| In the Python court, every point with x < 2.9 and y < 10 is `left_corner_3` | CrossHair, `equiv/symbolic/court_props.py` | confirmed over all paths (for that input set); the only independent check on the Python side |
| In the Python court, zone and `is_three` agree, shot type and `is_three` agree, `zone_of` returns one of the ten zones | CrossHair | no counterexample found, NOT exhaustive (CrossHair cannot reason through `math.hypot`). **Weak by design**: `zone_of` branches on `is_three`, so the first two restate the code; the third shows only that nothing raises |
| In the Rust court, below the corner length a three is exactly "more than 22 ft from the centre line"; a corner three is `LeftCorner3` exactly when x < 25 | Kani, `core/src/kani_proofs.rs` (`corner_rule`, `corner_side`) | **proved** for every f64 in the input box, with `hypot` and `corner_length` stubbed (below) |
| In the Rust court `zone_of` and `shot_type_of` agree with `is_three` on every f64 of the court, with no panic or overflow | Kani (`zone_agrees_with_is_three`, `shot_type_agrees_with_is_three`) | proved, but mostly **"no panic and no float trap on any court point"**: the agreement is near true by construction |

### Planted bugs (the checks can fail; `run_planted.sh`)
`>` changed to `>=` in the corner rule: `corner_rule` fails. A corner point answered as `MidRange`: `zone_agrees_with_is_three` fails. Corner sides swapped: `corner_side` fails.

### Limits, said plainly
- **`hypot` is not proved, and nothing here is about the arc.** The real one (a port of CPython's) made every harness time out (25 minutes, no result), so inside the proofs it is replaced by `max(|a|, |b|)`, which draws a square, not a circle. The proofs are about the zone logic (corners, sides, no panics), not about where the three-point arc is. That is covered only by the Hypothesis and Crossfuzz comparisons with Python (phases 1 and 2), which are samples.
- `corner_length` is replaced by 14.1977 in the corner harnesses (its `sqrt` is also too heavy). The unit test `corner_length_constant` pins the real value to within 1e-4 and above the constant. So the corner claims cover y up to 14.1977; **a sliver of y between 14.1977 and the real value (under 1e-4 ft) is not covered**.
- CrossHair found a float fact on the Python side: at x = 2.999999999999999, `x - 25` rounds to exactly -22.0, so the point counts as on the line (a two). "Strictly beyond the line" holds to float precision, not to the real number.
- CrossHair is a search, not a proof. Kani is bounded to the input box (0..50 by 0..47) and to what the harness says.
- Kani on this machine needs `cc` and `gcc` on PATH pointing to the Zig wrapper (`~/.local/bin/zigcc`): no system C compiler.

## Phase 5: Z3 relational check (ladder step 5, 2026-12-11)

Gate: `rust/equiv/run_relational.sh` (runs `setup.sh` first; the checks take about 2 minutes; it is also the last step of `run_gate.sh`). It reads two things outside `rust/`: the reference `backend/app/court.py` (its `Zone` enum and `CORNER_LENGTH`) and the recorded golden points; it changes nothing there. Script: `rust/equiv/relational/court_z3.py` (z3-solver 5.5.0, pinned).

Both `court.py` and `court.rs` are written as formulas over IEEE-754 binary64 (Z3's floating-point theory, round to
nearest even), each following its own source in the source's own style. Z3 is asked: is there a point where the zone
or the shot type differs?

| Claim | Evidence | Level |
|---|---|---|
| For **every** (x, y) in 0..50 by 0..47 (the box the API accepts: `CourtX`/`CourtY` in `backend/app/models.py`), and for **every** pair of f64 including NaN and infinities, `zone_of` and `shot_type_of` give the same answer in the Python and the Rust court, **if `hypot` is the same function on both sides** | Z3, query `unsat` for both domains | proved (relative to the hypot assumption and to the encodings) |
| The two encodings describe the real code | all 14,773 golden points: both encodings, with the real `math.hypot` value plugged in, give the recorded zone and shot type; the corner length computed by Z3 from each source equals `court.CORNER_LENGTH`; the golden set has points within 1e-6 of every boundary (arc 247, corner line 210, restricted circle 652, lane edge 624, free-throw line 321, elbow edges 624 and 642, corner length 321) and the script fails if one boundary had none; the zone list is built from `court.Zone` and must equal the names in `court.rs` | evidence (sampled), the review check for the encodings |
| The query can fail | nine planted changes to the Rust encoding (corner line `>=`, `y < corner_length`, top width, restricted circle, lane width, free-throw line, elbow x and elbow y limits, corner sides swapped) are each found `sat` with a concrete point, and each one also disagrees with 17 to 823 recorded golden points. A copy of the script with a wrong top width (8 changed to 9) makes the real query `sat` and the gate exit 1 | planted bugs |

### Limits, said plainly
- **`hypot` is an uninterpreted function, the same on both sides.** The claim is "the zone logic is the same, given the
  same hypot". That the Rust `pyfloat::hypot` equals CPython's `math.hypot` bit for bit is NOT shown here; it rests
  on phase 1 and 2 samples. Z3 cannot reason through the real algorithm (see phase 4).
- The `unsat` answer comes in under a second because the two encodings are nearly the same formula, and Z3 sees that.
  The proof is only as good as the encodings: they were written from the sources and checked against 14,773 real
  answers, not generated from the code. A line the encoder misreads would be missed unless the golden points hit it.
- The mutants change the encoding, not `court.rs` itself; the golden-point check is what ties the encoding to the real code. A timeout answer (`unknown`) fails the gate and says why; the real queries answer in under a second (`Z3_TIMEOUT_MS`, default 120 s).
- Only the court. Names, validators and chart numbers are not encoded (their inputs are strings and JSON, which
  Z3 handles badly); they stay at the evidence level of phases 1 and 3.

## Phase 3, PostgreSQL slice (2026-12-12)

Gate: `rust/equiv/run_postgres_gate.sh`, against a throwaway `postgres:16` container.

| Claim | Evidence | Level |
|---|---|---|
| The Rust server creates the same schema as the backend | `pg_dump --schema-only` of a database made by each, diffed (106 lines, identical) | exact for PostgreSQL 16 |
| The golden scenario gives the same answers | 49 of 49 steps | evidence (49 requests) |
| The two servers can use one database | each signs up and adds a shot; the other accepts the token and the password, shows the same shot and refuses the same email; each saves a chat (fake AI service) that the other shows and deletes (`pg_shared_check.py`) | evidence (10 checks) |
| Rust recovers when the database drops its connection | the connections are terminated on the server, the next request answers 200 | one case |
| Rust does not hang on a database that goes silent | the container is frozen: a request answers 500 after about 20 s (5 s check, 15 s reconnect) and 200 once it is back | one case |
| A silent old connection is replaced | through a proxy that stops answering the open connection but accepts new ones, the next request answers 200 (it hung for ever before the verifier found it) | one case |
| A busy port is a plain message | exit 2, no panic (it aborted with a double panic before the review) | one case |
| Random conversations give the same answers, each server on its own PostgreSQL database | 300 conversations (seed 7), 0 differences | evidence (sampled; the AI service is the fake one) |
| The gate can fail | a PostgreSQL-only bug (PATCH loses the note) was found after 20 conversations (the shared-database checks did not see it) | planted bug |

Limits: database contents are compared only through the API answers; TLS to a hosted database (Neon) is not tried; a
`String` with a NUL byte and other inputs PostgreSQL refuses are covered only as far as the fuzzer draws them;
concurrent writers to one database are not tested; while the database is down, waiting requests reconnect one after another (up to 15 s each). No time limit covers a query already running when its connection goes silent; a timed-out connection attempt leaves its thread behind.

## Phase 6, the AI service in Rust (2026-12-14)

Gate: `rust/equiv/run_ai_gate.sh`. The Python and Rust AI services run side by side and talk to one fake Groq
(`equiv/ai/fake_groq.py`). A case passes when both give the same status and body **and asked the provider the same
things**, request by request (the random prompt marker, the random id of a recovered call and the wording after
`Invalid JSON: ` are masked; tool results and arguments are compared as values). No key and no real model.

| Claim | Evidence | Level |
|---|---|---|
| Same answers and same provider requests on the written cases | about 270: good and bad answers, repairs and how they are counted, several tool calls in one reply, text, fences and thinking, cut-off and filtered answers, the call and token limits, every provider status, rate-limit waits, the two-model chain, the token, the settings, broken provider replies, odd HTTP requests, the 30 s and 60 s limits | evidence (chosen cases) |
| Same on random request bodies and random model answers | `--fuzz`, seeded; the counts are in the gate's output | evidence (sampled) |
| The comparison can fail | `equiv/ai/planted.py`: eight planted bugs. The first run missed one (a moved spot: only one place was ever used), which added the all-places case | planted bugs |

Differences the comparison found in the port while it was written, all fixed: retry budgets counted per response
and per tool name, a spent budget failing a response that also holds a good call, pydantic's different wording for
already-read and JSON arguments, text joined around thinking blocks without a gap, a JSON `null` body being a
wrong type here although it is a missing body in the backend, a date given as a huge integer, and a stack overflow
on deeply nested JSON that killed the Rust process.

About the Python service (copied, not changed): a `200` from the provider with no choice in it is answered with a
500 ("unexpected problem"), not the usual 502. The backend turns both into a 502 for the player.

Limits: the fake answers only the shapes we thought of; the real Groq and a real model were never called, so
nothing here says the Rust service gives good answers. Behaviour was recorded from pydantic-ai 2.71.0: an upgrade
can change it, and the gate is what would show it. The list of known differences is in `rust/ai-service/README.md`.
