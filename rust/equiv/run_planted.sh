#!/bin/sh
# Planted bugs: each mutant of core/src/court.rs must make its Kani harness FAIL. The file is restored afterwards.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/.."
f=core/src/court.rs
cp "$f" "$f.orig"
trap 'mv "$f.orig" "$f"' EXIT

check() { # name, harness, sed expression
  cp "$f.orig" "$f"
  sed -i "$3" "$f"
  if cmp -s "$f" "$f.orig"; then echo "$1: mutation did not apply"; exit 1; fi
  if timeout 600 cargo kani -Z stubbing -p hoops_core --harness "$2" 2>&1 | grep -q "VERIFICATION:- FAILED"; then
    echo "$1: caught by $2"
  else
    echo "$1: NOT caught by $2"; exit 1
  fi
}
check "corner line is >= instead of >" corner_rule 's/return (x - HOOP_X).abs() > CORNER_DISTANCE;/return (x - HOOP_X).abs() >= CORNER_DISTANCE;/'
check "corner answered as mid range" zone_agrees_with_is_three '0,/return if left { Zone::LeftCorner3 } else { Zone::RightCorner3 };/s//return Zone::MidRange;/'
check "corner sides swapped" corner_side '0,/return if left { Zone::LeftCorner3 } else { Zone::RightCorner3 };/s//return if left { Zone::RightCorner3 } else { Zone::LeftCorner3 };/'
echo "all planted bugs caught"
