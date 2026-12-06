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


def build_request(step: dict, tokens: dict[str, str], placeholders=(), strict: bool = True) -> dict:
    kwargs: dict = {}
    headers: dict[str, str] = {}
    if "auth" in step:
        if step["auth"] in tokens:
            headers["Authorization"] = f"Bearer {tokens[step['auth']]}"
        elif strict:
            raise SystemExit(f"step '{step['name']}': no saved login called '{step['auth']}'")
        else:  # a fuzzed login that failed earlier has no token: send one that cannot exist
            headers["Authorization"] = "Bearer no-such-login"
    if "auth_raw" in step:
        headers["Authorization"] = f"Bearer {step['auth_raw']}"
    headers.update(step.get("headers", {}))  # extra request headers, e.g. Origin for a CORS preflight
    path = step["path"] + "a" * step.get("query_pad", 0)
    for var, value in tokens.items():  # `{shot}` etc.: a value saved by an earlier step
        path = path.replace("{" + var + "}", str(value))
    for var in placeholders:  # declared in the scenario ("placeholders"): "0" until something is saved
        path = path.replace("{" + var + "}", "0")
    if "json" in step:
        body = dict(step["json"])
        if "note_pad" in step:
            body["note"] = "x" * step["note_pad"]
        # sent as escaped text so that lone surrogates (\ud800) can be sent too
        kwargs["content"] = json.dumps(body)
        headers["Content-Type"] = "application/json"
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


KEEP_MSG = True


def loosen_422(result: dict, keep_msg: bool | None = None) -> dict:
    """For a 422, keep each error's type, location and message text (the browser shows the message to the
    player); the echo of the input and the `ctx` details are allowed to differ between implementations."""
    keep_msg = KEEP_MSG if keep_msg is None else keep_msg
    body = result.get("body")
    if result.get("status") == 422 and isinstance(body, dict) and isinstance(body.get("detail"), list):
        fields = ("type", "loc", "msg") if keep_msg else ("type", "loc")
        detail = [{k: e.get(k) for k in fields} for e in body["detail"] if isinstance(e, dict)]
        return {**result, "body": {"detail": detail}}
    return result


def run(send, scenario: dict, strict: bool = True) -> list[dict]:
    tokens: dict[str, str] = {}
    results = []
    fields = set(scenario["masked_fields"])
    for step in scenario["steps"]:
        resp = send(build_request(step, tokens, scenario.get("placeholders", ()), strict))
        ctype = resp.headers.get("content-type", "").split(";")[0]
        if ctype == "application/json" and resp.content:
            body = resp.json()
            for var, key in step.get("save", {}).items():
                if key not in body and not strict:
                    continue  # a failed login has no token: normal in a fuzzed conversation
                if key not in body:
                    raise SystemExit(f"step '{step['name']}': no '{key}' in {resp.status_code} {body}")
                tokens[var] = str(body[key])  # tokens and ids are both used as text
            body = mask(body, fields | set(step.get("mask", [])))
        else:
            body = resp.text
        result = {
            "name": step["name"],
            "status": resp.status_code,
            "content_type": ctype,
            "retry_after": resp.headers.get("retry-after"),
            "body": body,
        }
        # which origin the server allowed (only when one was sent and allowed: the older golden files have no such key)
        if resp.headers.get("access-control-allow-origin") is not None:
            result["cors_origin"] = resp.headers["access-control-allow-origin"]
        results.append(result)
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
        from urllib.parse import urlparse

        if urlparse(base).port == 8000:
            raise SystemExit("refusing port 8000: that is the real app (this runner registers accounts and creates shots)")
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
    if mode == "url":  # another implementation: compare the kind and place of validation errors, not their wording
        expected = [loosen_422(e) for e in expected]
        results = [loosen_422(r) for r in results]
    bad = [(e, r) for e, r in zip(expected, results, strict=True) if e != r]
    for e, r in bad:
        print(f"DIFF at '{e['name']}':\n  expected {json.dumps(e)[:300]}\n  got      {json.dumps(r)[:300]}")
    print(f"{len(results) - len(bad)}/{len(results)} steps match")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
