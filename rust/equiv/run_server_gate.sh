#!/bin/sh
# Phase 3 gate: the Rust server against the Python backend. Needs ~/.cargo/bin and ~/.local/bin on PATH.
#   SEQUENCES=n  number of random conversations for the fuzzer (default 100; 400 is the long run)
# Uses ports 8021, 8022 and 8031 and throwaway databases only. Never port 8000.
set -e
cd "$(dirname "$0")"
./setup.sh
(cd .. && cargo build -q -p hoops_server && cargo test -q -p hoops_server)

echo "== the demo data still matches the Python generator"
(cd ../../backend && uv run python ../rust/equiv/make_demo_data.py --check)

echo "== the golden scenario replayed against the Rust server"
PID=$(./run_rust_server.sh 8031)
trap 'kill $PID 2>/dev/null || true' EXIT
sleep 2
(cd ../../backend && uv run python ../rust/equiv/run_scenario.py url http://127.0.0.1:8031 basic | tail -3)
kill $PID; trap - EXIT

echo "== random conversations, Python against Rust"
.venv/bin/python seqfuzz.py --spawn-python-vs-rust --sequences "${SEQUENCES:-100}" --length 40 --seed "${SEED:-1}" | tail -3
