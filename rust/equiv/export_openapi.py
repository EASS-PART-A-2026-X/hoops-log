"""Write the Python backend's OpenAPI document to rust/equiv/reference/openapi.json.

Run from backend/:  uv run python ../rust/equiv/export_openapi.py
Needs no server and touches no database file: the document is built from the app object.
"""

import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path.cwd()))  # the backend folder, so `app` imports

from app.main import app  # noqa: E402

out = Path(__file__).parent / "reference" / "openapi.json"
out.write_text(json.dumps(app.openapi(), indent=2, sort_keys=True) + "\n")
print(f"wrote {out} ({len(app.openapi()['paths'])} paths)", file=sys.stderr)
