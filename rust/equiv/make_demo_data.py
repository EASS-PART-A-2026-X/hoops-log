"""Write rust/server/src/demo_shots.json from the Python demo generator, and check it.

The demo shots come from `random.Random(7)`; copying Python's generator exactly would mean
copying its Mersenne Twister and every helper. Instead the 150 shots are written down once
(x, y, made, note, and how many days before today), and the Rust server serves that file.

  uv run python ../rust/equiv/make_demo_data.py          # (re)write the file
  uv run python ../rust/equiv/make_demo_data.py --check  # fail if the file differs from the Python generator

Run from backend/.
"""

import json
import sys
from datetime import date
from pathlib import Path

sys.path.insert(0, str(Path.cwd()))

from app.demo import demo_shots  # noqa: E402

TARGET = Path(__file__).parent.parent / "server" / "src" / "demo_shots.json"
ANCHOR = date(2000, 1, 1)


def build() -> list[dict]:
    return [
        {"x": s.x, "y": s.y, "made": s.made, "note": s.note, "days_ago": (ANCHOR - s.game_date).days}
        for s in demo_shots(today=ANCHOR)
    ]


if __name__ == "__main__":
    data = build()
    text = json.dumps(data, indent=0) + "\n"
    if "--check" in sys.argv:
        if TARGET.read_text() != text:
            raise SystemExit(f"{TARGET} differs from what app/demo.py produces: run without --check")
        print(f"demo data matches the Python generator ({len(data)} shots)")
    else:
        TARGET.write_text(text)
        print(f"wrote {TARGET} ({len(data)} shots)")
