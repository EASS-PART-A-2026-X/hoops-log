"""Prove the backend works on a real Postgres (the deployed database), throwaway names.

    cd backend && uv run python ../scripts/postgres_check.py

Checks, in order:
  1. a throwaway `postgres:16` container starts (port 15433, its own name)
  2. the WHOLE backend test suite passes against it (TEST_DATABASE_URL: every test
     gets freshly made tables on that server instead of an in-memory SQLite)
  3. a database made before accounts existed (a `shot` table without `owner_id`, with
     one shot in it) is upgraded when the server starts, and the shot is kept
  4. the real server on that database: sign up, save a shot, stop and start the server
     again, and the shot is still there (the data lives in Postgres, not in the process)

It never touches a database of yours: the container is removed at the end.
Run it from `backend/` (it uses that folder's Python, which has the Postgres driver).
Exit status 0 means every check passed.
"""

import contextlib
import json
import os
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

import psycopg

ROOT = Path(__file__).resolve().parent.parent
BACKEND = ROOT / "backend"
NAME, PG_PORT, API_PORT = "hoops-log-pg-check", 15433, 18200
URL = f"postgresql://postgres:pgcheck@127.0.0.1:{PG_PORT}/hoops_test"
API = f"http://127.0.0.1:{API_PORT}"
LOG = Path(tempfile.gettempdir()) / "hoops-log-pg-check-server.log"
results: list[tuple[str, bool, str]] = []


def docker(*args: str, check: bool = True) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["docker", *args], capture_output=True, text=True, check=check
    )


def wait_for_postgres() -> bool:
    for _ in range(60):
        try:
            with psycopg.connect(URL, connect_timeout=2):
                return True
        except psycopg.OperationalError:
            time.sleep(1)
    return False


def call(method: str, path: str, body: dict | None = None, token: str = ""):
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    data = json.dumps(body).encode() if body is not None else None
    request = urllib.request.Request(
        API + path, data=data, method=method, headers=headers
    )
    try:
        with urllib.request.urlopen(request, timeout=10) as response:
            return response.status, json.loads(response.read() or "null")
    except urllib.error.HTTPError as error:
        return error.code, None
    except OSError:
        return 0, None


def log_tail(lines: int = 15) -> str:
    """The end of what the server printed, so a failure can be understood."""
    try:
        return "\n".join(LOG.read_text().splitlines()[-lines:])
    except OSError:
        return "(no server log)"


def start_server() -> subprocess.Popen:
    env = {**os.environ, "DATABASE_URL": URL}
    log = LOG.open("a")
    server = subprocess.Popen(
        ["uv", "run", "fastapi", "run", "--host", "127.0.0.1", "--port", str(API_PORT)],
        cwd=BACKEND,
        env=env,
        stdout=log,
        stderr=subprocess.STDOUT,
        start_new_session=True,
    )
    for _ in range(60):
        if call("GET", "/health")[0] == 200:
            return server
        time.sleep(0.5)
    stop_server(server)
    raise RuntimeError("the server did not start on Postgres:\n" + log_tail())


def stop_server(server: subprocess.Popen) -> None:
    with contextlib.suppress(ProcessLookupError):
        os.killpg(server.pid, 15)
    try:
        server.wait(timeout=20)
    except subprocess.TimeoutExpired:  # it ignored the polite stop: end it
        with contextlib.suppress(ProcessLookupError):
            os.killpg(server.pid, 9)
        server.wait(timeout=20)


def main() -> int:
    LOG.unlink(missing_ok=True)
    try:
        docker("rm", "-f", NAME, check=False)
    except FileNotFoundError:
        results.append(
            ("docker is installed", False, "the docker command was not found")
        )
        return report()
    started = docker(
        "run", "-d", "--name", NAME, "-e", "POSTGRES_PASSWORD=pgcheck",
        "-e", "POSTGRES_DB=hoops_test",
        "-p", f"127.0.0.1:{PG_PORT}:5432", "postgres:16",
        check=False,
    )  # fmt: skip
    ok = started.returncode == 0 and wait_for_postgres()
    results.append(("throwaway Postgres 16 is up", ok, started.stderr[-200:]))
    if not ok:
        return report()
    try:
        suite = subprocess.run(
            ["uv", "run", "pytest", "-p", "no:cacheprovider"],
            cwd=BACKEND,
            env={**os.environ, "TEST_DATABASE_URL": URL},
            capture_output=True,
            text=True,
            check=False,
        )
        last = (suite.stdout.strip().splitlines() or ["no output"])[-1]
        results.append(
            ("whole backend test suite passes on Postgres", suite.returncode == 0, last)
        )

        # a database from before accounts: a plain `shot` table with no owner_id
        with psycopg.connect(URL, autocommit=True) as connection:
            connection.execute("DROP SCHEMA public CASCADE; CREATE SCHEMA public;")
            connection.execute(
                "CREATE TABLE shot (id SERIAL PRIMARY KEY, player VARCHAR NOT NULL, "
                "x DOUBLE PRECISION NOT NULL, y DOUBLE PRECISION NOT NULL, "
                "made BOOLEAN NOT NULL, game_date DATE NOT NULL, note VARCHAR NOT NULL)"
            )
            connection.execute(
                "INSERT INTO shot (player, x, y, made, game_date, note) "
                "VALUES ('old', 25, 6, true, '2026-10-01', 'before accounts')"
            )
        server = start_server()
        try:
            with psycopg.connect(URL) as connection:
                columns = {
                    row[0]
                    for row in connection.execute(
                        "SELECT column_name FROM information_schema.columns "
                        "WHERE table_name = 'shot'"
                    )
                }
                kept = connection.execute("SELECT count(*) FROM shot").fetchone()[0]
            results.append(
                (
                    "an old database is upgraded, its shot kept",
                    "owner_id" in columns and kept == 1,
                    f"owner_id column: {'owner_id' in columns}, shots kept: {kept}",
                )
            )
            account = {
                "email": "pg-check@example.com", "username": "pgcheck",
                "password": "a long throwaway password",
                "password_confirm": "a long throwaway password",
            }  # fmt: skip
            status, answer = call("POST", "/auth/register", account)
            token = answer["token"] if status == 201 and answer else ""
            saved = call("POST", "/shots", {"x": 25, "y": 10, "made": True}, token)[0]
            results.append(
                (
                    "sign up and save a shot on Postgres",
                    bool(token) and saved == 201,
                    f"{status}, {saved}",
                )
            )
        finally:
            stop_server(server)
        server = start_server()
        try:
            status, listing = call("GET", "/shots", token=token)
            ok = status == 200 and isinstance(listing, list) and len(listing) == 1
            results.append(
                (
                    "the shot is still there after a server restart",
                    ok,
                    f"{status}, {listing and len(listing)}",
                )
            )
        finally:
            stop_server(server)
    except RuntimeError as error:  # the server would not start: say why
        results.append(("the real server runs on Postgres", False, str(error)))
    finally:
        docker("rm", "-f", NAME, check=False)
    return report()


def report() -> int:
    for name, ok, detail in results:
        print(f"{'PASS' if ok else 'FAIL'}  {name}  {detail}".rstrip())
    failed = not all(ok for _, ok, _ in results)
    if failed and LOG.exists():
        print("--- the server's last output\n" + log_tail())
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
