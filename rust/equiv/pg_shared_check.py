"""Python and Rust on ONE Postgres database: what one server writes, the other reads and accepts.

Usage: pg_shared_check.py <python url> <rust url> <drop every database connection> <freeze the database> <thaw it>
Both servers must use the same (fake) AI service, so that each can save a chat.
Run by run_postgres_gate.sh. Exit 0 only if every check holds.
"""
import subprocess
import sys
import time

import httpx

py, rs, kill, pause, unpause = sys.argv[1:6]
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

for first, second, name in ((py, rs, "ChatFromPython"), (rs, py, "ChatFromRust")):
    auth = sign_up(first, name)
    said = httpx.post(f"{first}/chat", json={"messages": [{"role": "user", "text": "hello from " + name}]}, headers=auth, timeout=60)
    theirs = httpx.get(f"{second}/chat/history", headers=auth, timeout=30)
    own = httpx.get(f"{first}/chat/history", headers=auth, timeout=30)
    check(f"{name}: the other server shows the same two chat lines", said.status_code == 200 and theirs.status_code == 200 and theirs.json() == own.json() and "hello from " + name in theirs.text)
    gone = httpx.delete(f"{second}/chat/history", headers=auth, timeout=30)
    left = httpx.get(f"{first}/chat/history", headers=auth, timeout=30)
    check(f"{name}: Start over on the other server empties it", gone.status_code == 204 and "hello from" not in left.text)

auth = sign_up(rs, "Reconnect")
subprocess.run(kill, shell=True, check=True, capture_output=True)
after = httpx.get(f"{rs}/shots", headers=auth, timeout=30)
check("Rust answers after the database dropped its connection", after.status_code == 200 and after.json() == [])
# a database that stops answering without closing anything (the container is frozen)
subprocess.run(pause, shell=True, check=True, capture_output=True)
try:
    started = time.monotonic()
    try:
        status = httpx.get(f"{rs}/shots", headers=auth, timeout=60).status_code
    except httpx.TimeoutException:
        status = None
    took = time.monotonic() - started
finally:
    subprocess.run(unpause, shell=True, check=True, capture_output=True)
check(f"Rust gives up on a silent database instead of hanging (500 after {took:.0f} s)", status == 500 and took < 30)
again = httpx.get(f"{rs}/shots", headers=auth, timeout=60)
check("Rust answers again once the database is back", again.status_code == 200)
sys.exit(1 if failed else 0)
