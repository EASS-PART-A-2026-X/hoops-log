"""Record what the Python court geometry answers, as the reference for the Rust port.

Run from backend/:  uv run python ../rust/equiv/record_court_golden.py
Writes rust/equiv/reference/court_golden.csv: x,y,zone,shot_type.
Points: a 0.5 ft grid over the whole court plus every line and edge value, each also
nudged by one ulp either side, because the boundaries are where ports disagree.
"""

import csv
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path.cwd()))

from app import court  # noqa: E402

xs = [i * 0.5 for i in range(0, 101)]
ys = [j * 0.5 for j in range(0, 95)]
points = {(x, y) for x in xs for y in ys}

edges_x = [
    court.HOOP_X,
    court.HOOP_X - court.CORNER_DISTANCE,
    court.HOOP_X + court.CORNER_DISTANCE,
    court.HOOP_X - court.LANE_HALF_WIDTH,
    court.HOOP_X + court.LANE_HALF_WIDTH,
    court.HOOP_X - court.TOP_HALF_WIDTH,
    court.HOOP_X + court.TOP_HALF_WIDTH,
    court.HOOP_X - court.ELBOW_MAX_OFFSET,
    court.HOOP_X + court.ELBOW_MAX_OFFSET,
    0.0,
    50.0,
]
edges_y = [
    court.HOOP_Y,
    court.CORNER_LENGTH,
    court.FREE_THROW_LINE_Y,
    court.ELBOW_MIN_Y,
    court.ELBOW_MAX_Y,
    court.HOOP_Y + court.RESTRICTED_RADIUS,
    court.HOOP_Y + court.ARC_RADIUS,
    0.0,
    47.0,
]


def around(v: float) -> list[float]:
    return [math.nextafter(v, -math.inf), v, math.nextafter(v, math.inf)]


for x in edges_x:
    for y in ys + edges_y:
        points.update((a, y) for a in around(x))
for y in edges_y:
    for x in xs + edges_x:
        points.update((x, b) for b in around(y))

# points on the two circles, at exact angles
for r in (court.RESTRICTED_RADIUS, court.ARC_RADIUS):
    for k in range(0, 361, 5):
        a = math.radians(k)
        px = court.HOOP_X + r * math.cos(a)
        py = court.HOOP_Y + r * math.sin(a)
        for qx in around(px):
            for qy in around(py):
                points.add((qx, qy))

out = Path(__file__).parent / "reference" / "court_golden.csv"
with out.open("w", newline="") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["x", "y", "zone", "shot_type"])
    for x, y in sorted(points):
        w.writerow([repr(x), repr(y), court.zone_of(x, y).value, court.shot_type_of(x, y).value])
print(f"wrote {out}: {len(points)} points", file=sys.stderr)
