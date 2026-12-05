#!/bin/sh
# Run the three campaigns on the REAL code, in parallel. Usage: run_real.sh <duration>  e.g. 5m
cd "$(dirname "$0")"
for t in court hypot text; do
  crossfuzz run $t.toml --build --stop-after "${1:-5m}" > work-$t.log 2>&1 &
done
wait
for t in court hypot text; do echo "== $t: $(grep 'Campaign finished' work-$t.log | tail -1)"; done
