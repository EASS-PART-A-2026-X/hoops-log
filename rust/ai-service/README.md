# hoops_ai: the AI service in Rust

The same `POST /chat` and `GET /health` as `ai-service/` (Python), built to be compared with it. The Python
service stays the one that runs the app.

```bash
cargo run -p hoops_ai -- --port 8031        # AI_MODEL=test needs no key
equiv/run_ai_gate.sh                        # compare the two, from rust/
```

The gate is run by hand. It is not a step of the CI workflow (it needs the Python service's environment and takes
several minutes), so nothing automatic compares the two services.

Settings are the Python service's: `AI_MODEL` (`test`, `groq:<name>`, or a comma-separated chain),
`GROQ_API_KEY`, `GROQ_BASE_URL`, `AI_SERVICE_TOKEN`, `AI_REQUIRE_TOKEN`. No model was added.

## How it is compared

The Python service's behaviour lives mostly in Pydantic AI: what it sends to Groq, how it asks the model to
repair a bad answer, when it moves to the next model. That was recorded from the outside: both services talk to
a fake Groq (`equiv/ai/fake_groq.py`), and `equiv/ai/compare.py` requires the same status and body from both
**and the same requests to the provider**. The instructions and the tool schema are exported from the Python
service (`equiv/ai/export_prompt.py`), and the gate fails when they are stale.

## Known differences

- No `/docs`, `/redoc` or `/openapi.json` pages: they are 404 here.
- Only Groq (and `test`). The Python service accepts any provider Pydantic AI knows; here another name is a 503.
- `AI_MODEL=test` answers the fixed `{"reply":"a","proposals":[]}` that Pydantic AI's test model gives, without
  running the loop.
- The wording after `Invalid JSON: ` sent back to the model is the parser's own and differs. Type and place match.
- A 422 has `type`, `loc` and `msg` but no `input` or `ctx` (the backend, the only caller, reads neither).
- Request JSON nested thousands of levels deep: Python answers 500 (it cannot echo it), this server 422.
- The repair message of a recovered Groq call (`tool_use_failed`) carries a fixed call id; Python's is random.
- An answer from the provider that is a JSON object but not a completion is only checked for a first choice.
  Other malformed shapes inside that choice are a 502 here and are not compared.
- Python cancels a call when the 60 s of the request are up; here each call's time limit is what is left of them.
- More than 64 chats at once: the rest wait in a queue, and the 60 s of a request start when its chat starts, not when it arrives.
- A request body over 4 MiB is a 413; one that cannot be read is a 400. Python's own limit was not compared.
- Settings are read as they are (an untrimmed `GROQ_API_KEY`, an empty `GROQ_BASE_URL`), as the Python service reads them.
- A caller who hangs up does not stop the model call that is under way.
- No model name from a real Groq answer, no real model and no TLS connection to Groq has been exercised.
