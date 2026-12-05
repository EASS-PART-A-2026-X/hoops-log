"""Gate for phase 0: the recorded court answers still match the Python court.

Run from backend/:  uv run python ../rust/equiv/replay_court_golden.py
"""

import csv
import sys
from pathlib import Path

sys.path.insert(0, str(Path.cwd()))

from app import court  # noqa: E402

rows = list(csv.DictReader((Path(__file__).parent / "reference" / "court_golden.csv").open()))
bad = [
    r
    for r in rows
    if (court.zone_of(float(r["x"]), float(r["y"])).value, court.shot_type_of(float(r["x"]), float(r["y"])).value)
    != (r["zone"], r["shot_type"])
]
print(f"{len(rows) - len(bad)}/{len(rows)} court points match")
sys.exit(1 if bad else 0)
