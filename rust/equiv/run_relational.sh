#!/bin/sh
# Phase 5 gate: Z3 relational check of the Python court against the Rust court. Exits non-zero unless
# the encodings match the golden points, both real queries are unsat and every planted mutant is found.
# Needs rust/equiv/.venv (run setup.sh first).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
"$here/.venv/bin/python" "$here/relational/court_z3.py"
