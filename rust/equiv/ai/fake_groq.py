"""A fake Groq for comparing the two AI services: no key, no network, no real model.

It answers `POST /openai/v1/chat/completions` from a script and remembers every request it got.
Control routes: `POST /_script` (a JSON list of answers, used in order; the last one repeats) and
`GET /_log` (the requests since the last script). An answer is
{"kind": "tool", "args": <str|object>} | {"kind": "text", "text": str} |
{"kind": "tools", "calls": [{"name": str, "args": ..}], "text": str} |
{"kind": "error", "status": int, "message": str, "headers": {..}} | {"kind": "sleep", "seconds": n} |
{"kind": "raw", "body": str, "status": int, "type": str}.

    python fake_groq.py PORT
"""

import json
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

LOCK = threading.Lock()
SCRIPT: list[dict] = []
LOG: list[dict] = []


def completion(model: str, answer: dict, tool: str) -> dict:
    message: dict = {"role": "assistant", "content": answer.get("text")}
    calls = answer.get("calls", [answer] if answer["kind"] == "tool" else [])
    if calls:
        message["tool_calls"] = [
            {
                "id": f"call_{number}",
                "type": "function",
                "function": {
                    "name": call.get("name", tool),
                    "arguments": call["args"]
                    if isinstance(call["args"], str)
                    else json.dumps(call["args"]),
                },
            }
            for number, call in enumerate(calls, 1)
        ]
    return {
        "id": "chatcmpl-fake",
        "object": "chat.completion",
        "created": 1_700_000_000,
        "model": model,
        "choices": [
            {
                "index": 0,
                "message": message,
                "finish_reason": answer.get(
                    "finish", "tool_calls" if calls else "stop"
                ),
            }
        ],
        "usage": answer.get(
            "usage",
            {"prompt_tokens": 100, "completion_tokens": 20, "total_tokens": 120},
        ),
    }


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args: object) -> None:
        pass

    def send(self, status: int, body: object, headers: dict | None = None) -> None:
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        for name, value in (headers or {}).items():
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self) -> None:
        with LOCK:
            self.send(200, LOG)

    def do_POST(self) -> None:
        body = json.loads(
            self.rfile.read(int(self.headers.get("Content-Length", 0))) or b"null"
        )
        if self.path == "/_script":
            with LOCK:
                SCRIPT[:] = body
                LOG.clear()
            return self.send(200, {})
        with LOCK:
            LOG.append({"path": self.path, "body": body})
            answer = SCRIPT.pop(0) if len(SCRIPT) > 1 else SCRIPT[0]
        if answer["kind"] == "raw":  # whatever bytes, to see how a broken provider is taken
            data = answer["body"].encode()
            self.send_response(answer.get("status", 200))
            self.send_header("Content-Type", answer.get("type", "application/json"))
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            return
        if answer["kind"] == "sleep":
            time.sleep(answer["seconds"])
            answer = {"kind": "text", "text": "late"}
        if answer["kind"] == "error":
            error = {"error": {"message": answer["message"], "type": "x"}}
            for field in ("code", "type", "failed_generation"):
                if field in answer:
                    error["error"][field] = answer[field]
            return self.send(answer["status"], error, answer.get("headers"))
        tools = body.get("tools") or [{"function": {"name": "final_result"}}]
        self.send(
            200, completion(body["model"], answer, tools[0]["function"]["name"])
        )


class Server(ThreadingHTTPServer):
    def handle_error(self, request: object, client_address: object) -> None:
        pass  # a caller that gave up on a slow answer is part of the test


if __name__ == "__main__":
    Server(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
