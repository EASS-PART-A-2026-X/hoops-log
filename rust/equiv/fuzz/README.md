# Differential fuzzing: Python backend against the Rust `hoops_core`

Ladder step 2. Two kinds of fuzzing, both comparing the Python backend (the reference) with the Rust port:

1. **Function fuzzing with Crossfuzz** (`court.toml`, `hypot.toml`, `text.toml`): the same bytes go to a Python target
   (`py/*.py`: the backend's own functions; the `hypot` target compares CPython's `math.hypot`, the function `court.py` calls, with the Rust port of it) and a Rust target (`rust/fuzz-targets/src/bin/*.rs`, calling `hoops_core`).
   Crossfuzz mutates the bytes, guided by the code coverage of both sides, and saves any input on which the two
   outputs differ. Outputs are compared byte for byte.
2. **Request-sequence fuzzing** (`../seqfuzz.py`): a random conversation with the HTTP API (sign-ups, logins, shot
   create/read/update/delete, bad requests), the same on two servers, every answer compared. Today both servers are the
   Python backend, because the Rust server does not exist yet (phase 3): that run proves the fuzzer itself (it must
   report nothing for identical servers and must catch planted differences). In phase 3, server B becomes the Rust
   server with `--b http://127.0.0.1:<port>`.

## How the bytes become inputs (the same rule on both sides)

Files: `py/decode.py` and `rust/fuzz-targets/src/lib.rs`. Short inputs are padded with zero bytes.

| Target | Rule |
|---|---|
| `court` | byte 0 mod 3 is the mode. Mode 0: x = bytes 1..9 and y = bytes 9..17 as raw little-endian f64 (every bit pattern, NaN and infinities included). Mode 1: x = u32(bytes 1..5) / 4294967295 * 50, y = u32(bytes 5..9) / 4294967295 * 47 (inside the court). Mode 2: like mode 1, then x and y are moved by `int8(byte 9) / 8` and `int8(byte 10) / 8` floats (toward zero), to land next to the lines. Output: `zone,shot_type,is_three`. |
| `hypot` | two raw little-endian f64 from bytes 0..8 and 8..16. Output: the result's bits in hex (`nan` for every NaN). |
| `text` | every 3 bytes make one code point (value mod 0x110000), at most 64. Output: the results of `printable_text`, `casefold`, `username_key`, `strip`, the username rule and the common-password check, as hex code points. |

## Run (from this folder; `~/.cargo/bin` and `~/.local/bin` on PATH; `../setup.sh` done once)

```sh
crossfuzz run court.toml --build --stop-after 5m      # one campaign; exit code 2 means findings
./run_real.sh 5m                                      # all three in parallel
cd .. && .venv/bin/python seqfuzz.py --spawn-python-pair --sequences 100 --seed 1
cd .. && .venv/bin/python seqfuzz.py --spawn-python-pair --mutant zone --sequences 20   # must find a difference
cd .. && .venv/bin/python seqfuzz.py --spawn-python-pair --with-chat --mutant history --sequences 30 --seed 5   # chat needs --with-chat
```

`crossfuzz` is the prebuilt release binary (checksum checked) in `~/.local/bin`. Findings and corpora go to
`work/` (not committed). The sequence fuzzer starts two throwaway servers on ports 8021 and 8022 with temporary
databases and raised rate limits, and refuses port 8000.

## Supply chain

`crossfuzz` comes from three places: the prebuilt coordinator binary (GitHub release, checksum checked), the PyPI
harness (pinned in `../requirements.txt`) and the crates.io harness (pinned `=0.0.1`, checksum in `Cargo.lock`). All
three are by the same author; the crate is very new and little used (28 downloads when checked). They run only on a
developer machine, never in the app or its CI. Check them again before upgrading.

## Things the first runs taught (see ../../VERIFICATION.md for results)

- Crossfuzz uses the files in `seeds/` only as starting points for mutation: they are **not** compared as they are.
  A planted bug that needs one exact input (the known `hypot` arc point) is therefore not caught through the seed.
  The fuzzer found that bug on its own within two minutes, by mutation.
- The random conversations first never logged in (most answers were 401). Each conversation now starts with a valid
  sign-up, ids refer to "the last shot this conversation created" (`{shot}`), and inputs are mostly valid.
- A stale server from a failed start made a false difference: the fuzzer now refuses a busy port and stops each
  server's whole process group.
