"""How the fuzzer's raw bytes become inputs: the twin of rust/fuzz-targets/src/lib.rs.

The rule is written in rust/equiv/fuzz/README.md. Keep the two decoders boring and identical.
"""

import math
import struct


def take(b: bytes, at: int, n: int) -> bytes:
    chunk = b[at : at + n]
    return chunk + b"\x00" * (n - len(chunk))


def court_point(b: bytes) -> tuple[float, float]:
    mode = (b[0] if b else 0) % 3
    if mode == 0:
        return struct.unpack("<d", take(b, 1, 8))[0], struct.unpack("<d", take(b, 9, 8))[0]
    u = float(struct.unpack("<I", take(b, 1, 4))[0])
    v = float(struct.unpack("<I", take(b, 5, 4))[0])
    x = u / 4294967295.0 * 50.0
    y = v / 4294967295.0 * 47.0
    if mode == 2:
        dx = int(struct.unpack("<b", take(b, 9, 1))[0] / 8)  # Rust: i8 / 8 truncates toward zero
        dy = int(struct.unpack("<b", take(b, 10, 1))[0] / 8)
        x = _nudge(x, dx)
        y = _nudge(y, dy)
    return x, y


def _nudge(v: float, delta: int) -> float:
    bits = struct.unpack("<q", struct.pack("<d", v))[0]
    bits = (bits + delta) & 0xFFFFFFFFFFFFFFFF
    return struct.unpack("<d", struct.pack("<Q", bits))[0]


def code_points(b: bytes) -> list[int]:
    out = []
    for i in range(0, min(len(b) // 3, 64) * 3, 3):
        out.append((b[i] | b[i + 1] << 8 | b[i + 2] << 16) % 0x110000)
    return out


def hex_cps(cps: list[int]) -> str:
    return ",".join(f"{c:x}" for c in cps)


def float_text(v: float) -> str:
    return "nan" if math.isnan(v) else f"{struct.unpack('<Q', struct.pack('<d', v))[0]:016x}"
