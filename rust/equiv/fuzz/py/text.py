import crossfuzz
from decode import code_points, hex_cps

from app.models import printable_text
from app.users import COMMON_PASSWORDS, USERNAME_PATTERN, username_key


def target(data: bytes) -> bytes:
    cps = code_points(data)
    s = "".join(map(chr, cps))
    try:
        printable_text(s)
        printable = "ok"
    except ValueError as e:
        printable = str(e)
    stripped = s.strip()
    valid = hex_cps([ord(c) for c in stripped]) if USERNAME_PATTERN.fullmatch(stripped) else "none"
    out = (
        f"printable={printable}\n"
        f"casefold={hex_cps([ord(c) for c in s.casefold()])}\n"
        f"key={hex_cps([ord(c) for c in username_key(s)])}\n"
        f"strip={hex_cps([ord(c) for c in stripped])}\n"
        f"valid={valid}\n"
        f"common={int(s.casefold() in COMMON_PASSWORDS)}"
    )
    return out.encode()


crossfuzz.fuzz(target)
