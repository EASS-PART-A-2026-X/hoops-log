#!/bin/sh
# Run the three campaigns on the REAL code, in parallel. Usage: run_real.sh <duration>  e.g. 5m
# Exit code: 0 = all three finished clean, 2 = some campaign saved findings, 1 = a campaign failed to run.
cd "$(dirname "$0")" || exit 1
rm -f .status-*
for t in court hypot text; do
  ( crossfuzz run $t.toml --build --stop-after "${1:-5m}" > work-$t.log 2>&1; echo $? > .status-$t ) &
done
wait
worst=0
for t in court hypot text; do
  code=$(cat .status-$t 2>/dev/null || echo 1)
  echo "== $t (exit $code): $(grep 'Campaign finished' work-$t.log | tail -1)"
  if [ "$code" = 1 ] || [ -z "$(grep 'Campaign finished' work-$t.log)" ]; then worst=1; fi
  if [ "$code" = 2 ] && [ "$worst" = 0 ]; then worst=2; fi
done
rm -f .status-*
exit $worst
