#!/bin/sh
# Start the Rust server on a throwaway database (RUST_DATABASE_URL, else a new SQLite file) and a port (default 8031), with the rate limits raised
# like the fuzz servers. Prints the PID (stop it with `kill <pid>`). Usage: run_rust_server.sh [port]
# Never port 8000, never the Python backend's database, never a real AI service (port 9: nothing listens).
PORT=${1:-8031}
DIR=$(mktemp -d /tmp/hoops-rust-XXXXXX)
cd "$(dirname "$0")/.." || exit 1
DATABASE_URL="${RUST_DATABASE_URL:-sqlite:///$DIR/rust.db}" LOGIN_ATTEMPTS=1000000 LOGIN_FAILURES=1000000 REGISTER_ATTEMPTS=1000000 AI_SERVICE_URL="${RUST_AI_URL:-http://127.0.0.1:9}" \
  setsid nohup target/debug/hoops_server --port "$PORT" > "$DIR/server.log" 2>&1 &
echo $!
