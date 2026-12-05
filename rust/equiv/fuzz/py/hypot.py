import math
import struct

import crossfuzz
from decode import float_text, take


def target(data: bytes) -> bytes:
    a = struct.unpack("<d", take(data, 0, 8))[0]
    b = struct.unpack("<d", take(data, 8, 8))[0]
    return float_text(math.hypot(a, b)).encode()


crossfuzz.fuzz(target)
