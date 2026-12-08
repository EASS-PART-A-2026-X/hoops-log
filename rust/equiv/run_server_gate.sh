#!/bin/sh
# Phase 3 gate: the Rust server against the Python backend. Needs ~/.cargo/bin and ~/.local/bin on PATH.
#   SEQUENCES=n  number of random conversations for the fuzzer (default 100; 400 is the long run)
# Uses ports 8013 (the e2e fake AI service, needs ~/.local/node), 8021, 8022 and 8031 and throwaway databases only. Never port 8000.
# Every step must succeed: a difference found by a checker fails the gate (its output goes to a file first, so
# a pipe into `tail` cannot hide the exit status).
set -e
cd "$(dirname "$0")"
WORK=$(mktemp -d /tmp/hoops-gate-XXXXXX)
./setup.sh
(cd .. && cargo build -q -p hoops_server && cargo test -q -p hoops_server)

echo "== the demo data still matches the Python generator"
(cd ../../backend && uv run python ../rust/equiv/make_demo_data.py --check)

echo "== the golden scenario replayed against the Rust server"
PID=$(./run_rust_server.sh 8031)
trap 'kill $PID 2>/dev/null || true' EXIT
sleep 2
if ! (cd ../../backend && uv run python ../rust/equiv/run_scenario.py url http://127.0.0.1:8031 basic) > "$WORK/golden.txt" 2>&1; then
  tail -20 "$WORK/golden.txt"; echo "GATE FAILED: the golden scenario differs"; exit 1
fi
tail -1 "$WORK/golden.txt"
kill $PID; trap - EXIT

echo "== random conversations, Python against Rust"
if ! .venv/bin/python seqfuzz.py --spawn-python-vs-rust --with-chat --sequences "${SEQUENCES:-100}" --length 40 --seed "${SEED:-1}" > "$WORK/fuzz.txt" 2>&1; then
  tail -8 "$WORK/fuzz.txt"; echo "GATE FAILED: the fuzzer found a difference or could not run"; exit 1
fi
tail -1 "$WORK/fuzz.txt"
echo "GATE PASSED"
