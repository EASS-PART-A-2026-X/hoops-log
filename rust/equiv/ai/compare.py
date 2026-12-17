"""Run the Python AI service and a Rust one side by side against the same fake Groq and compare.

    uv run --project ../../../ai-service python compare.py --rust ../../target/debug/hoops_ai [--only NAME]

Without --rust it prints what the Python service does. Ports 8031-8036; it stops only what it started."""

import argparse
import json
import os
import re
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

import random

import fuzz
from scenarios import BODIES, BODY, BROKEN, GOOD, HTTP, SCRIPTS, SLOW, error

HERE = Path(__file__).resolve().parent
AI = HERE.parents[2] / "ai-service"
FAKE, PY, RS = 8032, 8031, 8033
STARTED: list[subprocess.Popen] = []
LOGS = Path(tempfile.mkdtemp(prefix="ai-compare-"))


def call(port: int, path: str, body: object = None, headers: dict | None = None, raw: bytes | None = None):
    data = raw if raw is not None else (None if body is None else json.dumps(body).encode())
    request = urllib.request.Request(
        f"http://127.0.0.1:{port}{path}", data, {"Content-Type": "application/json", **(headers or {})}
    )
    try:
        with urllib.request.urlopen(request, timeout=100) as answer:
            return answer.status, json.loads(answer.read())
    except urllib.error.HTTPError as answer:
        content = answer.read()
        try:
            return answer.code, json.loads(content)
        except ValueError:
            return answer.code, content.decode()


def start(command: list[str], port: int, env: dict) -> subprocess.Popen:
    with socket.socket() as probe:
        if probe.connect_ex(("127.0.0.1", port)) == 0:
            sys.exit(f"port {port} is busy: not starting")
    keep = {k: v for k, v in os.environ.items() if not k.startswith(("AI_", "GROQ_"))}
    log = (LOGS / f"{port}-{len(STARTED)}.log").open("w")
    process = subprocess.Popen(command, cwd=AI, env={**keep, **env}, stdout=log, stderr=subprocess.STDOUT)
    STARTED.append(process)
    for _ in range(100):
        time.sleep(0.1)
        if process.poll() is not None:
            sys.exit(f"{command[0]} stopped at once: see {log.name}")
        with socket.socket() as probe:
            if probe.connect_ex(("127.0.0.1", port)) == 0:
                return process
    sys.exit(f"{command[0]} did not listen on {port}: see {log.name}")


def stop(*processes: subprocess.Popen) -> None:
    for process in processes:
        process.terminate()
    for process in processes:
        process.wait(10)


def tidy(log: list[dict]) -> list:
    """The provider requests without what differs by design: the random marker, and the wording of the
    JSON-syntax error (the two languages' parsers word it differently; type and place must match)."""
    text = json.dumps([entry["body"] for entry in log])
    text = re.sub(r"chat-[0-9a-f]{12}", "chat-MARKER", text)
    # Groq's refused tool call gets an id made up by the service: random in Python
    text = re.sub(r"pyd_ai_[0-9a-z_]+", "pyd_ai_ID", text)
    text = re.sub(r"Invalid JSON: [^\\\"]*", "Invalid JSON: ...", text)
    bodies = json.loads(text)
    for body in bodies:
        for message in body["messages"]:
            # tool results and tool arguments are JSON inside a string: compare the values
            if message.get("role") == "tool":
                message["content"] = json.loads(message["content"])
            for one in message.get("tool_calls", []):
                try:
                    one["function"]["arguments"] = json.loads(one["function"]["arguments"])
                except ValueError:
                    pass
    return bodies


def ask(port: int, script: list, body: object = BODY, **kw):
    call(FAKE, "/_script", script)
    answer = call(port, "/chat", body, **kw)
    return answer, tidy(call(FAKE, "/_log")[1])


def first_difference(a: object, b: object, where: str = "") -> str:
    if isinstance(a, dict) and isinstance(b, dict):
        for key in sorted({*a, *b}):
            if json.dumps(a.get(key, "<absent>"), sort_keys=True) != json.dumps(b.get(key, "<absent>"), sort_keys=True):
                return first_difference(a.get(key, "<absent>"), b.get(key, "<absent>"), f"{where}.{key}")
    if isinstance(a, list) and isinstance(b, list) and len(a) == len(b):
        for i, (x, y) in enumerate(zip(a, b, strict=True)):
            if json.dumps(x, sort_keys=True) != json.dumps(y, sort_keys=True):
                return first_difference(x, y, f"{where}[{i}]")
    return f"{where}:\n    python {json.dumps(a)[:600]}\n    rust   {json.dumps(b)[:600]}"


def comparable(answer):
    """422 bodies: type, place and message must match (`input` and `ctx` are not compared)."""
    status, body = answer
    if status == 422 and isinstance(body, dict):
        body = [{k: e[k] for k in ("type", "loc", "msg")} for e in body["detail"]]
    return [status, body]


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--rust")
    parser.add_argument("--only")
    parser.add_argument("--show", action="store_true", help="print what was asked after the first call")
    parser.add_argument("--fuzz", type=int, default=0, help="also N random bodies and N random model answers")
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--slow", action="store_true", help="also the cases that wait for the time limits")
    args = parser.parse_args()
    if args.fuzz and not args.rust:
        parser.error("--fuzz compares two servers: give --rust")
    python = [str(AI / ".venv/bin/python"), "-m", "uvicorn", "app.main:app", "--port"]
    rust = [str(Path(args.rust).resolve()), "--port"] if args.rust else None
    start([python[0], str(HERE / "fake_groq.py"), str(FAKE)], FAKE, {})
    failed, total = [], 0

    def check(name: str, python_side, rust_side) -> None:
        nonlocal total
        total += 1
        if rust is None:
            (status, body), log = python_side
            print(f"{name:28} {status} calls={len(log)} {json.dumps(body)[:150]}")
            if args.show and log:
                for message in log[-1]["messages"][2:]:
                    print("      ", json.dumps(message, ensure_ascii=False)[:700])
            return
        a = {"answer": comparable(python_side[0]), "asked": python_side[1]}
        b = {"answer": comparable(rust_side[0]), "asked": rust_side[1]}
        # as text: Python's `==` would call 1, 1.0 and true the same
        if json.dumps(a, sort_keys=True) != json.dumps(b, sort_keys=True):
            failed.append(name)
            print(f"DIFFERENT {name}{first_difference(a, b)}")

    def group(env: dict, cases: list) -> None:
        """Both services with the same settings; each case is (name, script, body, request extras)."""
        cases = [c for c in cases if not args.only or args.only == c[0]]
        if not cases:
            return
        base = {"GROQ_BASE_URL": f"http://127.0.0.1:{FAKE}", **env}
        running = [start([*python, str(PY)], PY, base)]
        if rust:
            running.append(start([*rust, str(RS)], RS, base))
        for name, script, body, extra in cases:
            a = ask(PY, script, body, **extra)
            check(name, a, ask(RS, script, body, **extra) if rust else None)
        if rust:
            for path, body in (("/health", None), ("/nothing", None), ("/chat", None), ("/health", {})):
                a, b = call(PY, path, body), call(RS, path, body)
                if a != b:
                    failed.append(f"{path} {env}")
                    print(f"DIFFERENT {path} {body}: {a} {b}")
        stop(*running)

    one = {"AI_MODEL": "groq:openai/gpt-oss-120b", "GROQ_API_KEY": "fake"}
    chain = {"AI_MODEL": "groq:openai/gpt-oss-120b, groq:openai/gpt-oss-20b", "GROQ_API_KEY": "fake"}
    try:
        group(one, [(n, s, BODY, {}) for n, s in SCRIPTS.items()])
        group(one, [(f"body: {n}", [GOOD], b, {}) for n, b in BODIES.items()])
        group(one, [("not JSON", [GOOD], None, {"raw": b"{nope"}), ("no body", [GOOD], None, {"raw": b""})])
        group(chain, [(f"chain: {n}", s, BODY, {}) for n, s in SCRIPTS.items()])
        group(one, [(f"broken: {n}", s, BODY, {}) for n, s in BROKEN.items()])
        group(chain, [(f"chain broken: {n}", s, BODY, {}) for n, s in BROKEN.items()])
        group(one, [(f"http: {n}", [GOOD], None if "raw" in extra else BODY, extra) for n, extra in HTTP.items()])
        if args.slow:
            group(one, [(f"slow: {n}", s, BODY, {}) for kind, n, s in SLOW if kind == "one"])
            group(chain, [(f"slow: {n}", s, BODY, {}) for kind, n, s in SLOW if kind == "chain"])
        group(chain, [
            ("chain: 429 then 500", [error(429, "try again in 1s"), error(500)], BODY, {}),
            ("chain: 429, 429, good", [error(429, "try again in 1s"), error(429, "try again in 2s"), GOOD], BODY, {}),
            ("chain: 408, 408", [error(408), error(408)], BODY, {}),
            ("chain: 408, 500", [error(408), error(500)], BODY, {}),
            ("chain: 500, quota", [error(500), error(402)], BODY, {}),
        ])
        group({"AI_MODEL": "groq:llama-3.3-70b-versatile", "GROQ_API_KEY": "fake"}, [("llama", [GOOD], BODY, {})])
        token = {**one, "AI_SERVICE_TOKEN": " s3cret "}
        group(token, [
            ("token missing", [GOOD], BODY, {}),
            ("token wrong", [GOOD], BODY, {"headers": {"X-Service-Token": "no"}}),
            ("token right", [GOOD], BODY, {"headers": {"X-Service-Token": "s3cret"}}),
            ("token wrong, bad body", [GOOD], {}, {}),
        ])
        group({}, [("no model", [GOOD], BODY, {}), ("no model, bad body", [GOOD], {}, {})])
        group({"AI_MODEL": "groq:openai/gpt-oss-120b"}, [("no key", [GOOD], BODY, {})])
        group({"AI_MODEL": chain["AI_MODEL"]}, [("chain: no key", [GOOD], BODY, {})])
        group({"AI_MODEL": "test"}, [("test model", [GOOD], BODY, {})])
        if args.fuzz:
            random.seed(args.seed)
            group(one, [(f"fuzz body {i}", [GOOD], fuzz.body(), {}) for i in range(args.fuzz)])
            group(chain, [(f"fuzz answer {i}", fuzz.script(), BODY, {}) for i in range(args.fuzz)])
        if rust and not args.only:
            total += 1
            env = {**os.environ, "AI_REQUIRE_TOKEN": "true", "AI_SERVICE_TOKEN": " "}
            codes = [
                subprocess.run([*command, str(port)], cwd=AI, env=env, capture_output=True, timeout=30).returncode
                for command, port in ((python, PY), (rust, RS))
            ]
            if 0 in codes:
                failed.append("start without a required token")
                print(f"DIFFERENT start without a required token: exit codes {codes}")
    finally:
        stop(*[p for p in STARTED if p.poll() is None])
    if rust:
        print(f"{total} cases, {len(failed)} different. Server logs: {LOGS}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
