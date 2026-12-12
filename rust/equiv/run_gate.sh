#!/bin/sh
# Phase 1 gate. Needs ~/.cargo/bin and ~/.local/bin on PATH (see setup.sh).
# HYP_EXAMPLES=n sets the number of random inputs per property (default 20000).
set -e
cd "$(dirname "$0")"
./setup.sh
(cd .. && cargo test -q)
PYTHONPATH=../../backend .venv/bin/python -m pytest tests -q
./run_relational.sh
