#!/bin/sh
# Phase 3 gate on PostgreSQL: the Rust server against the Python backend, each on a throwaway database in a
# throwaway postgres:16 container. Needs ~/.cargo/bin and ~/.local/bin on PATH, and Docker (DOCKER=path if
# `docker` is not on PATH). SEQUENCES=n random conversations (default 100). Ports 8013, 8021, 8022, 8031,
# 8032, 15444. Never port 8000.
set -e
cd "$(dirname "$0")"
DOCKER=${DOCKER:-docker}
NAME=hoops-rust-gate-pg
PG=postgresql://postgres:pgcheck@127.0.0.1:15444
WORK=$(mktemp -d /tmp/hoops-pg-gate-XXXXXX)
PIDS=""
./setup.sh
(cd .. && cargo build -q -p hoops_server && cargo test -q -p hoops_server)

cleanup() {
  for pid in $PIDS; do kill -- "-$pid" 2>/dev/null || kill "$pid" 2>/dev/null || true; done
  "$DOCKER" rm -f "$NAME" >/dev/null 2>&1 || true
}
trap cleanup EXIT
"$DOCKER" run -d --name "$NAME" -e POSTGRES_PASSWORD=pgcheck -p 127.0.0.1:15444:5432 postgres:16 >/dev/null
i=0
until "$DOCKER" exec "$NAME" pg_isready -q -h 127.0.0.1 -U postgres; do
  i=$((i + 1)); [ "$i" -lt 60 ] || { echo "GATE FAILED: postgres did not start"; exit 1; }; sleep 2
done
sql() { "$DOCKER" exec "$NAME" psql -q -v ON_ERROR_STOP=1 -U postgres -c "$1"; }
for db in schema_py schema_rs golden_test fuzz_py fuzz_rs shared_test; do sql "CREATE DATABASE $db"; done

python_tables() {
  (cd ../../backend && DATABASE_URL="$PG/$1" uv run python -c "import app.main; from app.db import create_db_and_tables as c; c()")
}
dump() {
  "$DOCKER" exec "$NAME" pg_dump -U postgres --schema-only "$1" | tr -d '\r' | grep -v -e '^--' -e '^$' -e '^\\'
}

echo "== the two servers make the same schema"
python_tables schema_py
PID=$(RUST_DATABASE_URL="$PG/schema_rs" ./run_rust_server.sh 8031); PIDS="$PID"; sleep 2
kill "$PID"; PIDS=""; sleep 1
dump schema_py > "$WORK/py.sql"; dump schema_rs > "$WORK/rs.sql"
grep -q "CREATE TABLE public.shot" "$WORK/py.sql" || { echo "GATE FAILED: no schema to compare"; exit 1; }
diff "$WORK/py.sql" "$WORK/rs.sql" || { echo "GATE FAILED: the schemas differ"; exit 1; }
echo "same ($(wc -l < "$WORK/py.sql") lines)"

echo "== the golden scenario replayed against the Rust server on Postgres"
PID=$(RUST_DATABASE_URL="$PG/golden_test" ./run_rust_server.sh 8031); PIDS="$PID"; sleep 2
if ! (cd ../../backend && uv run python ../rust/equiv/run_scenario.py url http://127.0.0.1:8031 basic) > "$WORK/golden.txt" 2>&1; then
  tail -20 "$WORK/golden.txt"; echo "GATE FAILED: the golden scenario differs"; exit 1
fi
tail -1 "$WORK/golden.txt"
kill "$PID"; PIDS=""

echo "== one database, both servers; and a dropped connection"
python_tables shared_test
(cd ../../backend && DATABASE_URL="$PG/shared_test" exec setsid uv run uvicorn app.main:app --port 8032 --log-level warning) > "$WORK/py-server.log" 2>&1 &
PY_PID=$!
RS_PID=$(RUST_DATABASE_URL="$PG/shared_test" ./run_rust_server.sh 8031); PIDS="$PY_PID $RS_PID"
i=0
until curl -sf http://127.0.0.1:8032/health >/dev/null && curl -sf http://127.0.0.1:8031/health >/dev/null; do
  i=$((i + 1)); [ "$i" -lt 60 ] || { tail -5 "$WORK/py-server.log"; echo "GATE FAILED: a server did not start"; exit 1; }; sleep 1
done
KILL="\"$DOCKER\" exec $NAME psql -q -U postgres -c \"SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = 'shared_test' AND pid <> pg_backend_pid()\""
.venv/bin/python pg_shared_check.py http://127.0.0.1:8032 http://127.0.0.1:8031 "$KILL" || { echo "GATE FAILED: shared database"; exit 1; }
for pid in $PIDS; do kill -- "-$pid" 2>/dev/null || kill "$pid" 2>/dev/null || true; done; PIDS=""

echo "== random conversations, Python against Rust, each on Postgres"
if ! SEQFUZZ_PYTHON_DB="$PG/fuzz_py" SEQFUZZ_RUST_DB="$PG/fuzz_rs" .venv/bin/python seqfuzz.py --spawn-python-vs-rust --with-chat --sequences "${SEQUENCES:-100}" --length 40 --seed "${SEED:-1}" > "$WORK/fuzz.txt" 2>&1; then
  tail -12 "$WORK/fuzz.txt"; echo "GATE FAILED: the fuzzer found a difference or could not run"; exit 1
fi
tail -1 "$WORK/fuzz.txt"
echo "GATE PASSED"
