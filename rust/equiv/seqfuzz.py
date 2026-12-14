"""Differential request-sequence fuzzer: the same random conversation against two servers.

  python seqfuzz.py --a http://127.0.0.1:8021 --b http://127.0.0.1:8022 --sequences 100 --seed 1
  python seqfuzz.py --spawn-python-pair --sequences 100 --seed 1          # Python vs Python
  python seqfuzz.py --spawn-python-pair --mutant zone --sequences 100     # must find a difference

A sequence is a scenario file (the same JSON as scenarios/*.json), built from a seed, so it is
replayable and does not depend on the answers. Both servers see exactly the same history; the
answers are compared step by step (status, content type, Retry-After, body with the volatile
fields masked). The first difference is saved to findings/ with both answers.

Never uses port 8000 or a real database: spawned servers use throwaway databases (a new SQLite file, or for
--spawn-python-vs-rust the local test databases named in SEQFUZZ_PYTHON_DB and SEQFUZZ_RUST_DB) on ports 8021/8022.
"""

import argparse
import re
from urllib.parse import urlsplit
import json
import os
import random
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from urllib.parse import urlparse

import httpx

sys.path.insert(0, str(Path(__file__).parent))
from run_scenario import loosen_422, mask, run  # noqa: E402

HERE = Path(__file__).parent
BACKEND = HERE.parent.parent / "backend"
MASKED = {"token", "created_at", "expires_at"}

NAMES = ["ana", "bob", "Cleo_9", "dan.k", "ANA", "ａｎａ", "x", "a" * 31, "bad name", "קובי", "émile", "ok-name_1"]
GOOD_PASSWORD = "correct horse battery"
PASSWORDS = [GOOD_PASSWORD, "short", "password123", "ana", "p" * 129, "pässwörd-long-enough", " " * 10, "\ud800" + "x" * 12, "tab\tin the middle ok"]
NOTES = ["", "layup", "x" * 200, "x" * 201, "שלום", "bell\x07", "\ud800", "line\nbreak", "￾", "  padded  "]
DATES = ["2026-11-01", "2026-02-30", "2026-13-01", "", "2999-01-01", "1999-12-31", 20261201, None, "2026-1-1", "2026-12-05"]
MADE = [True, False, "yes", "no", 1, 0, "maybe", None, "true", 2, "1"]
FLOATS = [0, 50, 47, -1, 51, 25, 5.25, 12.5, 30.123456789, 1e308, "12", "abc", None, True, 2.5, 46.9999999, 0.0000001]


def pick(rng, items):
    return items[rng.randrange(len(items))]


def person(rng, k):
    name = pick(rng, NAMES) if rng.random() < 0.6 else f"user{k}"
    return {"email": f"{name}{k}@example.com" if rng.random() < 0.9 else pick(rng, ["nope", "a@b", "", "A@Example.COM"]),
            "username": name, "password": pick(rng, PASSWORDS) if rng.random() < 0.5 else GOOD_PASSWORD}


def court_value(rng, top):
    # mostly valid numbers, so the valid paths get exercised; the rest come from the nasty list
    return round(rng.uniform(0, top), rng.choice([0, 1, 3, 9])) if rng.random() < 0.8 else pick(rng, FLOATS)


def shot_body(rng, full):
    made = rng.choice([True, False]) if rng.random() < 0.8 else pick(rng, MADE)
    body = {"x": court_value(rng, 50), "y": court_value(rng, 47), "made": made}
    if rng.random() < 0.6:
        body["game_date"] = pick(rng, DATES[:1] + DATES[-1:]) if rng.random() < 0.7 else pick(rng, DATES)
    if rng.random() < 0.4:
        body["note"] = pick(rng, NOTES)
    if rng.random() < 0.05:
        body[pick(rng, ["zone", "player", "owner_id", "id"])] = "x"
    if not full:  # a patch sends only some fields
        body = {k: v for k, v in body.items() if rng.random() < 0.5}
    return body


CHAT_PATHS = ["/chat", "/chat/status", "/chat/history"]


CHAT_WORDS = ["hello", "I hit one from the corner", "vague", "how am i doing", "context", "markdown", "simulate down", "simulate busy",
              "simulate garbage", "yesterday corner", "  padded  ", "שלום", "x" * 2000, "x" * 2001, "bell\x07", ""]
CHAT_STATS = {"player": "ana", "attempts": 10, "made": 4, "fg_pct": 40.0, "three_attempts": 3, "three_made": 1, "three_pct": 33.3,
              "zones": [{"zone": "paint", "attempts": 5, "made": 3, "pct": 60.0, "nba_pct": 55.0}], "nba_fg": 46.5, "nba_three": 36}


def chat_step(rng, auth):
    r = rng.random()
    if r < 0.55:
        turns = [{"role": pick(rng, ["user", "deni"]), "text": pick(rng, CHAT_WORDS)} for _ in range(rng.randrange(0, 3))]
        turns.append({"role": "user" if rng.random() < 0.9 else "deni", "text": pick(rng, CHAT_WORDS)})
        body = {"messages": turns}
        if rng.random() < 0.5:
            body["stats"] = pick(rng, [CHAT_STATS, {**CHAT_STATS, "made": 99}, {"attempts": "x"}, None, 5])
        if rng.random() < 0.4:
            body["today"] = pick(rng, ["2026-12-05", "2026-12-06", "nope", None])
        if rng.random() < 0.08:
            body["extra"] = 1
        return {"method": "POST", "path": "/chat", "json": body, **auth()}
    if r < 0.7:
        return {"method": "GET", "path": "/chat/status", **auth()}
    if r < 0.88:
        return {"method": "GET", "path": "/chat/history", **auth()}
    return {"method": pick(rng, ["DELETE", "DELETE", "POST", "PUT"]), "path": pick(rng, ["/chat/history", "/chat/history", "/chat", "/chat/status"]), **auth()}


def sequence(rng, index, length, skip_chat=False):
    steps, users, registered = [], [], []
    # every conversation starts with a valid sign-up: without a login most steps would stop at 401
    first = f"fz{index}_{rng.randrange(10**6)}"
    steps.append({"name": f"s{index}.reg", "method": "POST", "path": "/auth/register", "save": {"u0": "token"},
                  "json": {"email": f"{first}@example.com", "username": first, "password": GOOD_PASSWORD, "password_confirm": GOOD_PASSWORD}})
    users.append("u0")
    registered.append(first)

    def auth():
        r = rng.random()
        if r < 0.75 and users:
            return {"auth": pick(rng, users)}
        if r < 0.85:
            return {"auth_raw": pick(rng, ["garbage", "x y", "a" * 500, "Bearer"])}
        return {}

    def sid():
        if rng.random() < 0.65:
            return "{shot}"  # the last shot this conversation created
        return pick(rng, [1, 2, 3, rng.randrange(1, 400), 0, -1, 10**12, "abc", "1.5"])

    for n in range(length):
        r = rng.random()
        step = {"name": f"s{index}.{n}"}
        if not skip_chat and rng.random() < 0.15:
            step |= chat_step(rng, auth)
        elif r < 0.10:
            who = f"u{len(users)}"
            reg = person(rng, f"{index}x{n}")
            reg["password_confirm"] = reg["password"] if rng.random() < 0.9 else GOOD_PASSWORD
            if rng.random() < 0.05:
                reg["extra"] = 1
            step |= {"method": "POST", "path": "/auth/register", "json": reg, "save": {who: "token"}}
            users.append(who)
            registered.append(reg["username"])
        elif r < 0.18:
            who = f"u{len(users)}"
            good = rng.random() < 0.7
            body = {"login": pick(rng, registered) if good else pick(rng, NAMES), "password": GOOD_PASSWORD if good else pick(rng, PASSWORDS)}
            step |= {"method": "POST", "path": "/auth/login", "json": body, "save": {who: "token"}}
            users.append(who)
        elif r < 0.23:
            step |= {"method": "GET", "path": "/auth/me", **auth()}
        elif r < 0.26:
            step |= {"method": "POST", "path": "/auth/logout", **auth()}
        elif r < 0.50:
            step |= {"method": "POST", "path": "/shots", "json": shot_body(rng, True), "save": {"shot": "id"}, **auth()}
        elif r < 0.58:
            step |= {"method": "GET", "path": "/shots", **auth()}
        elif r < 0.66:
            step |= {"method": "GET", "path": f"/shots/{sid()}", **auth()}
        elif r < 0.78:
            step |= {"method": "PATCH", "path": f"/shots/{sid()}", "json": shot_body(rng, False), **auth()}
        elif r < 0.86:
            step |= {"method": "DELETE", "path": f"/shots/{sid()}", **auth()}
        elif r < 0.91:
            step |= {"method": "GET", "path": pick(rng, ["/chart.svg", "/chart.svg?player=ana", "/chart.svg?player=%E2%82%AA", "/shots/?limit=5", "/shots?limit=0", "/shots?offset=-1&limit=3", "/shots?limit=1_0", "/shots?limit=%205%20", "/health/", "/auth/me/"]), **auth()}
        elif r < 0.93:
            step |= {"method": "GET", "path": "/demo/shots", "mask": ["game_date"], **auth()}
        elif r < 0.95:
            step |= {"method": "GET", "path": "/health"}
        elif r < 0.965:
            # a CORS preflight (or an ordinary request that names an origin): allowed and refused origins, methods, headers
            origin = pick(rng, ["http://localhost:5173", "http://127.0.0.1:5173", "http://localhost:5174", "https://evil.example", "null"])
            hdrs = {"Origin": origin}
            if rng.random() < 0.8:
                hdrs["Access-Control-Request-Method"] = pick(rng, ["GET", "POST", "PATCH", "DELETE", "PUT", "OPTIONS", "get", "HEAD"])
                if rng.random() < 0.7:
                    hdrs["Access-Control-Request-Headers"] = pick(rng, ["content-type", "authorization, content-type", "Content-Type , Authorization", "x-custom", "cookie", "accept,x-a,x-b", "ACCEPT-LANGUAGE", "x-requested-with, content-type"])
            step |= {"method": pick(rng, ["OPTIONS", "OPTIONS", "OPTIONS", "GET", "POST"]), "path": pick(rng, ["/shots", "/auth/login", "/health", "/nope", "/chart.svg", "/shots/1"]), "headers": hdrs}
        elif r < 0.98:
            step |= {"method": "POST", "path": "/shots", "raw": pick(rng, ["{not json", "[]", "null", '{"x": NaN, "y": 1, "made": true}', '"str"', "",
                                      '{"x": 1, "x": 2, "y": 3, "made": true}', '{"x": 1, "y": 1, "made": true, "made": "maybe"}',
                                      '{"x": ' + "9" * 4301 + ', "y": 1, "made": true}', '{"x": ' + "9" * 4300 + ', "y": 1, "made": true}',
                                      '{"x": 1.5e999, "y": -1e999, "made": true}', '[' * 950 + ']' * 950]),
                     "content_type": pick(rng, ["application/json", "text/plain"]), **auth()}
        else:
            step |= {"method": pick(rng, ["PUT", "GET", "DELETE", "POST"]), "path": pick(rng, [p for p in ["/nope", "/shots/", "/auth", *CHAT_PATHS] if not (skip_chat and p in CHAT_PATHS)]), **auth()}
        steps.append(step)
    return {"masked_fields": sorted(MASKED), "placeholders": ["shot"], "steps": steps}


def sender(base):
    client = httpx.Client(base_url=base, timeout=60)
    return lambda req: client.request(**req)


def stop(proc):
    """`uv run` starts the server as a child: stop the whole group, not only the wrapper, and
    wait until it is gone, so the next run does not find the port still busy."""
    try:
        os.killpg(proc.pid, signal.SIGTERM)
    except ProcessLookupError:
        return
    try:
        proc.wait(timeout=10)
    except subprocess.TimeoutExpired:
        os.killpg(proc.pid, signal.SIGKILL)
        proc.wait(timeout=10)


def port_is_free(port):
    import socket

    with socket.socket() as sock:
        return sock.connect_ex(("127.0.0.1", port)) != 0


AI_PORT = 8013
FAKE_AI = HERE.parent.parent / "frontend" / "e2e" / "fake-ai.mjs"
CHAT_ENV = {"AI_SERVICE_URL": f"http://127.0.0.1:{AI_PORT}", "AI_RATE_LIMIT": "100000"}


def spawn_fake_ai():
    """The e2e suite's stand-in AI service (no model, no network): both servers talk to this one."""
    node = Path.home() / ".local" / "node" / "bin" / "node"
    if not node.exists() or not FAKE_AI.exists():
        raise SystemExit(f"--with-chat needs {node} and {FAKE_AI}")
    if not port_is_free(AI_PORT):
        raise SystemExit(f"port {AI_PORT} is already in use: stop it first")
    proc = subprocess.Popen([str(node), str(FAKE_AI)], env={**os.environ, "E2E_AI_PORT": str(AI_PORT)}, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
    for _ in range(50):
        try:
            if httpx.get(f"http://127.0.0.1:{AI_PORT}/health", timeout=2).status_code == 200:
                return proc
        except httpx.HTTPError:
            time.sleep(0.2)
    stop(proc)
    raise SystemExit("the fake AI service did not start")


USE_ENV_DATABASES = False  # only for Python against Rust: two Python servers must not share one database


def env_database(name):
    """A Postgres address from the environment for a spawned server: only a local throwaway database."""
    url = os.environ.get(name) if USE_ENV_DATABASES else None
    if url:
        parts = urlsplit(url)
        if parts.scheme != "postgresql" or parts.hostname not in ("localhost", "127.0.0.1") or "test" not in re.split(r"[^a-z0-9]+", parts.path.lower()) or parts.query:
            raise SystemExit(f"{name} must be a postgresql:// database on this machine with 'test' as a word of its name")
    return url


def spawn(port, mutant):
    if not port_is_free(port):
        raise SystemExit(f"port {port} is already in use (an old fuzz server?): stop it first")
    tmp = tempfile.mkdtemp(prefix=f"seqfuzz-{port}-")
    env = {**os.environ, "DATABASE_URL": env_database("SEQFUZZ_PYTHON_DB") or f"sqlite:///{tmp}/fuzz.db", "LOGIN_ATTEMPTS": "1000000",
           "LOGIN_FAILURES": "1000000", "REGISTER_ATTEMPTS": "1000000", "PYTHONPATH": f"{HERE}:{BACKEND}", **(CHAT_ENV if WITH_CHAT else {})}
    target = "seqfuzz_mutants:app" if mutant else "app.main:app"
    if mutant:
        env["SEQFUZZ_MUTANT"] = mutant
    # the server's output goes to a file: an unread pipe would block the server once it fills up
    log_path = Path(tmp) / "server.log"
    with log_path.open("wb") as log:
        proc = subprocess.Popen(["uv", "run", "uvicorn", target, "--port", str(port), "--log-level", "warning", "--app-dir", str(HERE) if mutant else "."],
                                cwd=BACKEND, env=env, stdout=log, stderr=log, start_new_session=True)
    for _ in range(100):
        if proc.poll() is not None:  # it died: no point waiting
            break
        try:
            if httpx.get(f"http://127.0.0.1:{port}/health", timeout=2).status_code == 200:
                return proc
        except httpx.HTTPError:
            pass
        time.sleep(0.3)
    stop(proc)
    raise SystemExit(f"server on {port} did not start; its log ({log_path}) ends:\n{log_path.read_text()[-600:]}")


RUST_BIN = HERE.parent / "target" / "debug" / "hoops_server"
WITH_CHAT = False


def spawn_rust(port):
    if not RUST_BIN.exists():
        raise SystemExit(f"{RUST_BIN} is missing: build it first (cargo build -p hoops_server)")
    sources = [*(HERE.parent / "server" / "src").rglob("*"), *(HERE.parent / "core" / "src").rglob("*.rs")]
    newest = max((p.stat().st_mtime for p in sources if p.is_file()), default=0)
    if newest > RUST_BIN.stat().st_mtime:
        raise SystemExit("the Rust sources are newer than target/debug/hoops_server: run `cargo build -p hoops_server` first, so the fuzzer does not test an old binary")
    if not port_is_free(port):
        raise SystemExit(f"port {port} is already in use (an old fuzz server?): stop it first")
    tmp = tempfile.mkdtemp(prefix=f"seqfuzz-rust-{port}-")
    env = {**os.environ, "DATABASE_URL": env_database("SEQFUZZ_RUST_DB") or f"sqlite:///{tmp}/fuzz.db", "LOGIN_ATTEMPTS": "1000000",
           "LOGIN_FAILURES": "1000000", "REGISTER_ATTEMPTS": "1000000", **(CHAT_ENV if WITH_CHAT else {})}
    log_path = Path(tmp) / "server.log"
    with log_path.open("wb") as log:
        proc = subprocess.Popen([str(RUST_BIN), "--port", str(port)], env=env, stdout=log, stderr=log, start_new_session=True)
    for _ in range(100):
        if proc.poll() is not None:
            break
        try:
            if httpx.get(f"http://127.0.0.1:{port}/health", timeout=2).status_code == 200:
                return proc
        except httpx.HTTPError:
            pass
        time.sleep(0.2)
    stop(proc)
    raise SystemExit(f"rust server on {port} did not start; its log ({log_path}) ends:\n{log_path.read_text()[-600:]}")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--a")
    ap.add_argument("--b")
    ap.add_argument("--spawn-python-pair", action="store_true")
    ap.add_argument("--spawn-python-vs-rust", action="store_true", help="A = Python backend, B = the Rust server (both throwaway)")
    ap.add_argument("--loose-422", action="store_true", help="compare validation errors by type, location and message (default for Python vs Rust); the input echo and ctx are not compared")
    ap.add_argument("--type-loc-only", action="store_true", help="with --loose-422: leave the message text out of the comparison")
    ap.add_argument("--with-chat", action="store_true", help="send chat requests too (off by default, so no run can reach a real AI service by accident). With a --spawn option this starts the e2e suite's fake AI service on port 8013; with --a/--b the servers use whatever AI service they are set up with")
    ap.add_argument("--mutant", help="make server B differ on purpose (see seqfuzz_mutants.py)")
    ap.add_argument("--sequences", type=int, default=50)
    ap.add_argument("--length", type=int, default=40)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--findings", default=str(HERE / "fuzz" / "work" / "seqfuzz"))
    args = ap.parse_args()
    global USE_ENV_DATABASES
    USE_ENV_DATABASES = args.spawn_python_vs_rust

    if args.mutant and not args.spawn_python_pair:
        raise SystemExit("--mutant only applies to the server that --spawn-python-pair starts")
    if not (args.spawn_python_pair or args.spawn_python_vs_rust) and not (args.a and args.b):
        raise SystemExit("give --a and --b (two server addresses), --spawn-python-pair or --spawn-python-vs-rust")
    global WITH_CHAT
    if args.spawn_python_vs_rust:
        args.loose_422 = True
    WITH_CHAT = args.with_chat and (args.spawn_python_vs_rust or args.spawn_python_pair)
    if args.mutant == "history" and not args.with_chat:
        raise SystemExit("--mutant history needs --with-chat: without chat requests it cannot be seen")
    procs = []
    if WITH_CHAT:
        procs.append(spawn_fake_ai())
    if args.spawn_python_pair:
        try:
            procs.append(spawn(8021, None))
            procs.append(spawn(8022, args.mutant))
        except BaseException:
            for p in procs:
                stop(p)
            raise
        args.a, args.b = "http://127.0.0.1:8021", "http://127.0.0.1:8022"
    if args.spawn_python_vs_rust:
        try:
            procs.append(spawn(8021, None))
            procs.append(spawn_rust(8022))
        except BaseException:
            for p in procs:
                stop(p)
            raise
        args.a, args.b = "http://127.0.0.1:8021", "http://127.0.0.1:8022"
    for url in (args.a, args.b):
        if urlparse(url).port == 8000:
            raise SystemExit("refusing port 8000: that is the real app")
    send_a, send_b = sender(args.a), sender(args.b)
    rng = random.Random(args.seed)
    steps_run = diffs = 0
    from collections import Counter
    hist = Counter()
    try:
        for i in range(args.sequences):
            scenario = sequence(rng, i, args.length, skip_chat=not args.with_chat)
            ra, rb = run(send_a, scenario, strict=False), run(send_b, scenario, strict=False)
            if args.loose_422:
                keep = not args.type_loc_only
                ra, rb = [loosen_422(r, keep) for r in ra], [loosen_422(r, keep) for r in rb]
            steps_run += len(ra)
            hist.update((st["method"], r["status"]) for st, r in zip(scenario["steps"], ra, strict=True))
            bad = [(s, a, b) for s, a, b in zip(scenario["steps"], ra, rb, strict=True) if a != b]
            if bad:
                diffs += 1
                out = Path(args.findings)
                out.mkdir(parents=True, exist_ok=True)
                (out / f"seed{args.seed}-seq{i}.json").write_text(json.dumps(
                    {"seed": args.seed, "sequence": i, "scenario": scenario,
                     "first_difference": {"step": bad[0][0], "a": bad[0][1], "b": bad[0][2]}}, indent=1, default=str))
                print(f"DIFFERENCE in sequence {i}, step {bad[0][0]['name']}: {json.dumps(bad[0][1])[:200]} <-> {json.dumps(bad[0][2])[:200]}")
                break  # the two servers now hold different data: later answers would be noise
    finally:
        for p in procs:
            stop(p)
    print("answers seen (method, status): " + ", ".join(f"{m} {c}={n}" for (m, c), n in sorted(hist.items())))
    print(f"{args.sequences if not diffs else i + 1} sequences, {steps_run} steps compared, {diffs} difference(s)")
    return 2 if diffs else 0


if __name__ == "__main__":
    sys.exit(main())
