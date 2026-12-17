"""Write the Python AI service's instructions and output-tool schema for the Rust one to include.

    cd ai-service && uv run python ../rust/equiv/ai/export_prompt.py            # write
    cd ai-service && uv run python ../rust/equiv/ai/export_prompt.py --check    # fail if stale
"""

import json
import sys
import threading
from http.server import ThreadingHTTPServer
from pathlib import Path

from pydantic_ai import Agent
from pydantic_ai.models.groq import GroqModel
from pydantic_ai.providers.groq import GroqProvider

sys.path.insert(0, str(Path.cwd()))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import fake_groq  # noqa: E402
from app.agent import INSTRUCTIONS  # noqa: E402
from app.schemas import AgentChatResult  # noqa: E402

OUT = Path(__file__).resolve().parents[2] / "ai-service" / "src"


def tool(model: str) -> dict:
    """The tool exactly as it goes on the wire (the library rewrites the schema for Groq)."""
    server = ThreadingHTTPServer(("127.0.0.1", 0), fake_groq.Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    fake_groq.LOG.clear()
    fake_groq.SCRIPT[:] = [{"kind": "tool", "args": {"reply": "x"}}]
    provider = GroqProvider(api_key="fake", base_url=f"http://127.0.0.1:{server.server_port}")
    Agent(GroqModel(model, provider=provider), output_type=AgentChatResult).run_sync("x")
    server.shutdown()
    server.server_close()
    return fake_groq.LOG[0]["body"]["tools"][0]


files = {
    "instructions.txt": INSTRUCTIONS.strip(),
    # the library writes the schema a little differently for a model it can hold to it strictly
    "tool.json": json.dumps(tool("openai/gpt-oss-120b"), indent=1) + "\n",
    "tool-other.json": json.dumps(tool("llama-3.3-70b-versatile"), indent=1) + "\n",
}
stale = [n for n, text in files.items() if not (OUT / n).exists() or (OUT / n).read_text() != text]
if "--check" in sys.argv:
    sys.exit(f"stale: {stale}" if stale else 0)
for name, text in files.items():
    (OUT / name).write_text(text)
