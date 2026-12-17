#!/bin/sh
# Phase 6 gate: the Rust AI service against the Python one, both talking to a fake Groq. No key, no real model.
#   FUZZ=n   random bodies and random model answers per seed (default 300)
#   SEEDS    default "1 2 3"
#   SLOW=0   skip the cases that wait for the 30 s and 60 s limits (they are on by default, about 3 minutes)
# Needs ~/.cargo/bin and ~/.local/bin on PATH. Uses ports 8031-8033 and stops only what it started.
# Every step must succeed.
set -e
cd "$(dirname "$0")"
PY=../../ai-service/.venv/bin/python
(cd ../../ai-service && uv sync -q)
(cd .. && cargo build -q -p hoops_ai && cargo test -q -p hoops_ai)

echo "== the instructions and the tool schema still match the Python service"
(cd ../../ai-service && PYDANTIC_AI_NO_BANNER=1 uv run -q python ../rust/equiv/ai/export_prompt.py --check)

echo "== fixed cases"
if [ "${SLOW:-1}" = 1 ]; then slow=--slow; else slow=; fi
$PY ai/compare.py --rust ../target/debug/hoops_ai $slow

for seed in ${SEEDS:-1 2 3}; do
  echo "== random requests and answers, seed $seed"
  $PY ai/compare.py --rust ../target/debug/hoops_ai --fuzz "${FUZZ:-300}" --seed "$seed"
done

echo "== the comparison can fail: planted bugs"
$PY ai/planted.py
echo "GATE PASSED"
