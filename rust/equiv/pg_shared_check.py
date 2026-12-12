"""Python and Rust on ONE Postgres database: what one server writes, the other reads and accepts.

Usage: pg_shared_check.py <python url> <rust url> <command that drops every database connection>
Run by run_postgres_gate.sh. Exit 0 only if every check holds.
"""
import subprocess
import sys

import httpx

py, rs, kill = sys.argv[1], sys.argv[2], sys.argv[3]
failed = []


def check(name: str, ok: bool) -> None:
    print(f"  {'ok  ' if ok else 'FAIL'} {name}")
    if not ok:
        failed.append(name)


def sign_up(base: str, name: str) -> dict:
    body = {"email": f"{name}@example.com", "username": name, "password": "correct-horse-9", "password_confirm": "correct-horse-9"}
    r = httpx.post(f"{base}/auth/register", json=body, timeout=30)
    r.raise_for_status()
    return {"Authorization": f"Bearer {r.json()['token']}"}


for first, second, name in ((py, rs, "MadeByPython"), (rs, py, "MadeByRust")):
    auth = sign_up(first, name)
    shot = httpx.post(f"{first}/shots", json={"x": 3.0, "y": 2.5, "made": True, "note": "שלום", "game_date": "2026-01-31"}, headers=auth, timeout=30)
    shot.raise_for_status()
    mine = httpx.get(f"{second}/shots", headers=auth, timeout=30)
    check(f"{name}: the other server accepts the token and shows the same shot", mine.status_code == 200 and mine.json() == [shot.json()])
    login = httpx.post(f"{second}/auth/login", json={"login": name, "password": "correct-horse-9"}, timeout=30)
    check(f"{name}: the other server accepts the password", login.status_code == 200)
    taken = httpx.post(f"{second}/auth/register", json={"email": f"{name}@example.com", "username": "Other" + name, "password": "correct-horse-9", "password_confirm": "correct-horse-9"}, timeout=30)
    check(f"{name}: the other server refuses the same email (409)", taken.status_code == 409)

auth = sign_up(rs, "Reconnect")
subprocess.run(kill, shell=True, check=True, capture_output=True)
after = httpx.get(f"{rs}/shots", headers=auth, timeout=30)
check("Rust answers after the database dropped its connection", after.status_code == 200 and after.json() == [])
sys.exit(1 if failed else 0)
