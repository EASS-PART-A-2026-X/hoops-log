import crossfuzz
from decode import court_point

from app import court


def target(data: bytes) -> bytes:
    x, y = court_point(data)
    return f"{court.zone_of(x, y).value},{court.shot_type_of(x, y).value},{int(court.is_three(x, y))}".encode()


crossfuzz.fuzz(target)
