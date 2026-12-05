"""Run a scenario file against an API and record or check the answers.

  record   run against the Python backend in-process, write reference/<name>_golden.json
  check    run against the Python backend in-process, compare with the golden file
  url URL  run against a server at URL (the Rust one, later), compare with the golden file

Run from backend/ so `app` imports:
  uv run python ../rust/equiv/run_scenario.py record basic
The in-process run uses a throwaway SQLite file and cheap password hashing; it never
touches port 8000 or real data.
"""

import json
import os
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).parent


def load(name: str) -> dict:
    return json.loads((HERE / "scenarios" / f"{name}.json").read_text())


def build_request(step: dict, tokens: dict[str, str]) -> dict:
    kwargs: dict = {}
    headers: dict[str, str] = {}
    if "auth" in step:
        headers["Authorization"] = f"Bearer {tokens[step['auth']]}"
    if "auth_raw" in step:
        headers["Authorization"] = f"Bearer {step['auth_raw']}"
    path = step["path"] + "a" * step.get("query_pad", 0)
    if "json" in step:
        body = dict(step["json"])
        if "note_pad" in step:
            body["note"] = "x" * step["note_pad"]
        kwargs["json"] = body
    if "raw" in step:
        kwargs["content"] = step["raw"]
        headers["Content-Type"] = step.get("content_type", "text/plain")
    return {"method": step["method"], "url": path, "headers": headers, **kwargs}


def mask(value, fields):
    if isinstance(value, dict):
        return {k: ("<masked>" if k in fields else mask(v, fields)) for k, v in value.items()}
    if isinstance(value, list):
        return [mask(v, fields) for v in value]
    return value


def run(send, scenario: dict) -> list[dict]:
    tokens: dict[str, str] = {}
    results = []
    fields = set(scenario["masked_fields"])
    for step in scenario["steps"]:
        resp = send(build_request(step, tokens))
        ctype = resp.headers.get("content-type", "").split(";")[0]
        if ctype == "application/json" and resp.content:
            body = resp.json()
            for var, key in step.get("save", {}).items():
                if key not in body:
                    raise SystemExit(f"step '{step['name']}': no '{key}' in {resp.status_code} {body}")
                tokens[var] = body[key]
            body = mask(body, fields | set(step.get("mask", [])))
        else:
            body = resp.text
        results.append(
            {
                "name": step["name"],
                "status": resp.status_code,
                "content_type": ctype,
                "retry_after": resp.headers.get("retry-after"),
                "body": body,
            }
        )
    return results


def in_process_sender():
    tmp = tempfile.mkdtemp(prefix="equiv-")
    os.environ["DATABASE_URL"] = f"sqlite:///{tmp}/equiv.db"
    sys.path.insert(0, str(Path.cwd()))
    from fastapi.testclient import TestClient

    from app import security
    from app.main import app

    security.SCRYPT_N = 2**4  # cheap hashing: the answers do not depend on it
    client = TestClient(app)
    client.__enter__()  # runs the startup that makes the tables
    return lambda req: client.request(**req)


def url_sender(base: str):
    import httpx

    client = httpx.Client(base_url=base, timeout=30)
    return lambda req: client.request(**req)


def main() -> int:
    mode, *rest = sys.argv[1:]
    if mode == "url":
        base, name = rest
        send = url_sender(base)
    else:
        (name,) = rest
        send = in_process_sender()
    scenario = load(name)
    results = run(send, scenario)
    golden = HERE / "reference" / f"{name}_golden.json"
    if mode == "record":
        golden.write_text(json.dumps(results, indent=1, sort_keys=True) + "\n")
        print(f"wrote {golden} ({len(results)} steps)")
        return 0
    expected = json.loads(golden.read_text())
    bad = [(e, r) for e, r in zip(expected, results, strict=True) if e != r]
    for e, r in bad:
        print(f"DIFF at '{e['name']}':\n  expected {json.dumps(e)[:300]}\n  got      {json.dumps(r)[:300]}")
    print(f"{len(results) - len(bad)}/{len(results)} steps match")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
