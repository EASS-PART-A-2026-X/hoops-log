#!/bin/sh
# Phase 5 gate: Z3 relational check of the Python court against the Rust court. Exits non-zero unless
# the encodings match the golden points, the golden points reach every boundary, both real queries are
# unsat and every planted mutant is found. Runs setup.sh first (venv, pinned tools incl. z3-solver).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
"$here/setup.sh" >/dev/null
"$here/.venv/bin/python" "$here/relational/court_z3.py"
