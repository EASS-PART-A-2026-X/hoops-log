#!/bin/sh
# Phase 4 gate: CrossHair on the Python court, Kani on the Rust court.
# Needs: uv, cargo + Kani (cargo install --locked kani-verifier; cargo kani setup),
# and on a machine without gcc a `cc` and `gcc` that point to a C compiler (see VERIFICATION.md).
set -e
here=$(cd "$(dirname "$0")" && pwd)
echo "== CrossHair (Python court)"
(cd "$here/../../backend" && uv run --quiet --with crosshair-tool crosshair check --per_condition_timeout=90 ../rust/equiv/symbolic/court_props.py)
echo "no counterexample (bounded: see VERIFICATION.md)"
echo "== Kani (Rust court)"
cd "$here/.." && cargo test -q -p hoops_core corner_length_constant
for h in corner_rule zone_agrees_with_is_three shot_type_agrees_with_is_three; do
  timeout 600 cargo kani -Z stubbing -p hoops_core --harness "$h" 2>&1 | grep -E "VERIFICATION" | sed "s/^/$h: /"
done
