"""Write the Python backend's OpenAPI document to rust/equiv/reference/openapi.json.

Run from backend/:  uv run python ../rust/equiv/export_openapi.py
Needs no server. Importing the backend creates a database engine from DATABASE_URL, so this
script ALWAYS points it at a throwaway file first, whatever the environment says: it can
never open the real database (backend/data/app.db).
"""

import json
import os
import sys
import tempfile
from pathlib import Path

os.environ["DATABASE_URL"] = f"sqlite:///{tempfile.mkdtemp(prefix='equiv-openapi-')}/unused.db"

sys.path.insert(0, str(Path.cwd()))  # the backend folder, so `app` imports

from app.main import app  # noqa: E402

out = Path(__file__).parent / "reference" / "openapi.json"
out.write_text(json.dumps(app.openapi(), indent=2, sort_keys=True) + "\n")
print(f"wrote {out} ({len(app.openapi()['paths'])} paths)", file=sys.stderr)
