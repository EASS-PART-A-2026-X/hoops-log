#!/bin/sh
# Phase 4 gate: CrossHair on the Python court, Kani on the Rust court. Exits non-zero on any failure,
# timeout or build error (a harness counts only if Kani printed "VERIFICATION:- SUCCESSFUL").
# Needs: uv, cargo + Kani (cargo install --locked kani-verifier; cargo kani setup),
# and on a machine without gcc a `cc` and `gcc` on PATH that point to a C compiler (see VERIFICATION.md).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
HARNESSES="corner_rule corner_side zone_agrees_with_is_three shot_type_agrees_with_is_three"
out=$(mktemp)
trap 'rm -f "$out"' EXIT

echo "== CrossHair (Python court): exits non-zero on a counterexample"
(cd "$here/../../backend" && uv run --quiet --with crosshair-tool crosshair check --per_condition_timeout=90 ../rust/equiv/symbolic/court_props.py)

echo "== Kani (Rust court)"
cd "$here/.."
cargo test -q -p hoops_core corner_length_constant
for h in $HARNESSES; do
  status=0
  timeout 600 cargo kani -Z stubbing -p hoops_core --harness "$h" >"$out" 2>&1 || status=$?
  if [ "$status" -eq 0 ] && grep -q "VERIFICATION:- SUCCESSFUL" "$out"; then
    echo "$h: SUCCESSFUL"
  else
    echo "$h: NOT PROVED (exit $status)"; tail -15 "$out"; exit 1
  fi
done
echo "all harnesses proved"
