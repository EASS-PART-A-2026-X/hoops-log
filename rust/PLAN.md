# Rust port with cross-language equivalence checks: plan

Status: phases 0 to 6 done, PostgreSQL included (results at the end of this file and in VERIFICATION.md); phases 7-8 not started. Nothing outside `rust/` changes. The Python backend, AI service and
TypeScript frontend stay as they are and stay the **reference**.

## Question

How do we verify that two implementations in different languages are functionally equivalent?
For every valid input both must show the same observable behaviour:

- return values and complex data structures
- exceptions and errors
- state changes and side effects
- termination behaviour

Equivalence of arbitrary programs is undecidable. Testing and fuzzing give **evidence and counterexamples**;
formal methods give **proofs under stated assumptions**. Every claim in this folder says which of the two it is.

## Scope (decided with the owner)

- Full scope: backend, AI service, frontend.
- **No additional AI.** The Rust AI service keeps the same contract and calls the same hosted model
  (same provider chain, same fake models in tests). No new model, no AI-written proofs, no AI in the harness.
- Keep the verification line exactly as in the brief (below).

## The line and the flow (from the brief, kept as is)

Verification ladder, weakest to strongest:

1. Property-based testing: generate structured inputs, compare outputs.
2. Differential fuzzing: search automatically for behaviour differences.
3. Symbolic execution: explore execution paths with symbolic inputs.
4. Bounded model checking: exhaustive inside explicit bounds.
5. Relational verification: prove equivalence over a common formal representation.
6. Theorem proving: machine-checked proofs.

Architecture:

```
Python + Rust -> common input domain -> differential fuzzing -> symbolic execution
              -> common semantic model -> formal verification
```

Tool for each step:

| Step | Tool | Used for |
|---|---|---|
| bridge | PyO3 | call the Rust `core` crate from Python, same process, same inputs |
| property tests | Hypothesis | structured inputs, compare Python vs Rust outputs |
| differential fuzzing | Crossfuzz | same inputs into both, report any difference |
| symbolic (Python side) | CrossHair | paths and counterexamples of the Python pure functions |
| bounded model checking (Rust side) | Kani | no panic, no overflow, properties inside bounds |
| relational / SMT | Z3 | both functions encoded in one model, ask "can they differ?" |
| theorem proving | Lean 4 | machine-checked proof for the small pure core |

The **common input domain** is one written spec (`rust/equiv/domain.md` plus JSON Schemas): the legal values of x,
y, made, dates, names, passwords, request sequences. Every tool above draws from it, so "valid input" means the
same thing everywhere.

The **common semantic model** is a small pure model (zone, shot type, name keys, validation rules, chart numbers)
written once in a form Z3 and Lean can both read. Python and Rust are each shown equal to it, so they are equal
to each other.

## Layout

```
rust/
  Cargo.toml         workspace
  core/              pure logic (court zones, shot_type, name keys, validators, chart numbers)
  core-py/           PyO3 wrapper so Python can call `core`
  server/            axum + sqlx, same endpoints as backend/
  ai-service/        same contract as ai-service/
  web/               frontend in Rust compiled to WASM
  equiv/             domain spec, Hypothesis tests, Crossfuzz targets, CrossHair, Z3, golden fixtures
  lean/              Lean 4 model and proofs
  PLAN.md  VERIFICATION.md
```

## Phases (one PR each into `main`, regular merge, one request per PR)

Each phase has a **gate**: the previous phase's checks stay green, and the new phase's equivalence check reports
zero differences, or a recorded and explained one.

**Phase 0: reference freeze.** Install toolchain (rustup, Kani, uv for Python tools). Export the backend's
`openapi.json`; record golden request/response pairs from a throwaway Python backend (never port 8000, never real
data). Write `domain.md`. Gate: the golden set replays green against Python.

**Phase 1: `core` crate and the bridge.** Port `court.py`, name/validation rules from `models.py`/`users.py`,
`security.py` pure parts, chart number logic. PyO3 wrapper. Hypothesis compares Python and Rust on the shared
domain (ladder step 1). Gate: 0 differences over a large fixed-seed run.

**Phase 2: differential fuzzing.** Crossfuzz targets for each pure function, then a request-sequence fuzzer for
the HTTP layer (same random sequence to both servers, diff status, body shape, DB state) (ladder step 2).
Gate: 0 unexplained differences; each found difference is minimised and kept as a regression case.

**Phase 3: `server` crate.** Endpoints in this order: health, auth, shots CRUD, chart, demo, history, chat.
SQLite and Postgres. Same env settings (`DATABASE_URL`, limits, `CLIENT_IP_HEADER`, ...). Same tests ported.
Gate per group: the request-sequence fuzzer shows 0 diffs before the next group starts.

**Phase 4: symbolic and bounded checks** (ladder steps 3 and 4). CrossHair on Python pure functions; Kani on the
Rust ones: no panic, no overflow, zone and shot-type properties for every point in the court inside bounds.
Gate: all harnesses pass; the bounds are written down.

**Phase 5: relational check** (step 5). Z3: Python function and Rust function encoded in the common model, query
"exists input where outputs differ" returns unsat inside the stated domain. Gate: unsat, with the encoding reviewed.

**Phase 6: AI service in Rust.** Same `/chat` contract, same fallback chain, same limits and deadlines. The model
call stays an HTTP call. Equivalence is checked on the contract with fake models (identical fixtures both sides);
a real model is non-deterministic, so it is **not** claimed equal (documented). No new model is added.

**Phase 7: frontend in Rust (WASM).** Pure logic first (`stats`, `film`, `cardData`, `verdict`, `shooter` key rules)
into `core`, checked like phase 1; then the UI. Ported Vitest cases run against the WASM build; the Playwright e2e
suite runs against the Rust frontend with the same assertions. Gate: e2e green on both frontends. Biggest phase
by far (3D court and Deni are about 3k lines of Three.js).

**Phase 8: theorem proving** (step 6). Lean 4 model of the small pure core (zone and shot-type classification, name
keys) and a proof it matches the common model; the link from Lean to the Rust and Python code is the documented
assumption, not a proof. Gate: `lake build` green.

## Known difficulties (decide early, write the answer in VERIFICATION.md)

1. Password hashes and session tokens must be accepted across implementations (check the exact scheme in phase 0).
2. Float formatting in chart SVG: compare normalised numbers, or fix formatting in the spec.
3. Pydantic coercion quirks ("1.5", "yes" accepted today; a Python test records it): copy deliberately or change both.
4. Error message wording: pin status code and error shape exactly; wording is a separate explicit decision.
5. Time and randomness (tokens, dates, rate-limit windows): inject a clock and seed in both.
6. Limits of each tool: Kani and CrossHair are bounded, Hypothesis and Crossfuzz are samples, Lean covers only the
   modelled part. VERIFICATION.md lists, per claim, the level reached and the assumptions.

## Rules that stay

Never touch port 8000 or real data; throwaway backends only. No AI attribution lines. No links to other repos in
PR or commit text. Test in a real browser before saying a UI works. This work must not delay the EX3 deliverables
(evals, `v1.0.0`, video; due 11 Jan 2027).

## Phase 0 result (2026-12-05)

Done: Rust 1.100 installed for the user only (rustup, minimal profile). The machine has no C compiler, no libc
development files and no sudo, so the linker is Zig (`ziglang` Python package in `~/.local/zig-venv`, wrapper
`~/.local/bin/zigcc`, wired in `~/.cargo/config.toml`); a test program builds and runs. Reference frozen in
`rust/equiv/reference/`: `openapi.json` (12 paths, 18 operations, `export_openapi.py`), `court_golden.csv`
(14,773 points covering all 10 zones, edges and one-ulp neighbours, `record_court_golden.py`) and
`basic_golden.json` (49 HTTP steps from `scenarios/basic.json`, `run_scenario.py`). Gates: the golden files replay
green against Python (`replay_court_golden.py`: 14773/14773; `run_scenario.py check basic`: 49/49). The shared
input domain is written down in `rust/equiv/domain.md`, including the traps and the decisions still open.
Not yet installed (installed in the phase that needs them): Kani (phase 4), Hypothesis, CrossHair, Z3, Crossfuzz,
Lean (phases 1, 2, 4, 5, 8). Findings while recording: `chart.svg`, `demo/shots` and `/chat` need a login; a null
in a PATCH is ignored (200); the demo's dates move with today's date.

## Phase 1 result (2026-12-05)

Built: `rust/core` (`hoops_core`: court geometry, `printable_text`, `str.strip`, `casefold`, `username_key`, username
rule, common passwords, and `pyfloat::hypot`, a bit-exact port of Python's `math.hypot`), `rust/core-py` (PyO3
bridge, abi3), `rust/equiv/tests/test_core_equiv.py` (14 tests: 10 Hypothesis properties, the golden replay, the corner length, a fixed smallest-subnormal check and an every-code-point sweep) and `rust/equiv/run_gate.sh`.
Gate: green (Rust tests; 10 properties x 20,000 draws, about 5 minutes). Two real differences were found and fixed
(hypot in the last bit; Unicode 18 vs 16 tables) and two bugs were planted to prove the tests can fail; one of them
exposed a weak generator, now fixed. Details in VERIFICATION.md. Left for later phases: chart numbers (with the
chart endpoint), hashing, dates.

## Phase 2 result (2026-12-05)

Built: Crossfuzz (prebuilt release binary in `~/.local/bin`) with three function targets (`court`, `hypot`, `text`;
Python twin in `rust/equiv/fuzz/py/`, Rust in `rust/fuzz-targets/`), seeds, configs and `run_real.sh`; and
`rust/equiv/seqfuzz.py`, a differential request-sequence fuzzer that takes any two server addresses. Results: 0
differences on the real code (about 200,000 function executions; 16,400 HTTP steps Python against Python); four
planted bugs found; limits and the problems met along the way are in VERIFICATION.md. The Rust server does not
exist yet, so the HTTP fuzzer's real job (Python against Rust) starts in phase 3, where it is the gate for each
endpoint group; the raised rate limits and a way to start the Rust server on a temporary database will be needed there.

## Phase 3 result, first slice (2026-12-05)

`rust/server` (`hoops_server`: its own routing and JSON reading so FastAPI's edge cases can be copied; SQLite via
rusqlite; scrypt and SHA-256 tokens in the Python backend's formats) plus, in `hoops_core`, `pyjson`, `validate`,
`email` and `pyfloat::repr`, each tested against the Python library. Gate: `rust/equiv/run_server_gate.sh`.
Results: golden scenario 49/49, 400 random conversations (16,400 steps) with 0 differences, planted bugs found.
Not in this slice: the chat/AI endpoints, PostgreSQL, the API docs pages. The linker setup now also compiles C
(SQLite) through Zig: the `zigcc` wrapper translates Rust's target name. See `rust/server/README.md` for every
known difference.

## Phase 3 result, chat slice (2026-12-08)

`/chat`, `/chat/status` and `/chat/history` in `rust/server`, calling the same AI service as the Python backend;
`hoops_core::chat` and `messages` for the checks and the error texts. The gate now sends chat traffic too. Results
and what the work found: `VERIFICATION.md`. Not yet: PostgreSQL, the API docs pages, a run against a real model.

## Phase 5 result (2026-12-11)

`rust/equiv/relational/court_z3.py` and `rust/equiv/run_relational.sh`: Python and Rust court written as binary64 formulas;
Z3 finds no point where zone or shot type differs (the box the API accepts, 0..50 by 0..47, and all f64), with `hypot`
shared as an uninterpreted function (stated assumption: Rust's hypot equals CPython's is only sampled, phases 1-2).
Encodings checked on 14,773 golden points (which reach every boundary); nine planted mutants found. Last step of `run_gate.sh`.
See `VERIFICATION.md`.

## Phase 3 result, PostgreSQL slice (2026-12-12)

`rust/server/src/db.rs` speaks SQLite or PostgreSQL. Gate: `rust/equiv/run_postgres_gate.sh` (Docker). Results in
`VERIFICATION.md`. Not yet: a hosted database over TLS (Neon), the API docs pages.

## Phase 6 result (2026-12-14)

`rust/ai-service` (`hoops_ai`): `/chat` and `/health` with the same settings, fallback chain, repairs, limits and
deadlines. Gate: `rust/equiv/run_ai_gate.sh`: both services against a fake Groq, comparing answers and the
requests sent to the provider; eight planted bugs. Results and limits: `VERIFICATION.md`. Not claimed: anything
about a real model or the real Groq.
