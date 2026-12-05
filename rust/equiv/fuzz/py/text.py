import crossfuzz
from decode import code_points, hex_cps

from app.models import printable_text
from app.users import COMMON_PASSWORDS, _username, username_key


def target(data: bytes) -> bytes:
    cps = code_points(data)
    s = "".join(map(chr, cps))
    try:
        printable_text(s)
        printable = "ok"
    except ValueError as e:
        printable = str(e)
    stripped = s.strip()  # what the backend's Username type does first (strip_whitespace)
    try:
        _username(stripped)  # the backend's own username rule, not a copy of it
        valid = hex_cps([ord(c) for c in stripped])
    except ValueError:
        valid = "none"
    out = (
        f"printable={printable}\n"
        f"casefold={hex_cps([ord(c) for c in s.casefold()])}\n"
        f"key={hex_cps([ord(c) for c in username_key(s)])}\n"
        f"strip={hex_cps([ord(c) for c in stripped])}\n"
        f"valid={valid}\n"
        # the real rule is `value.casefold() in COMMON_PASSWORDS` inside the private `_password`, which also
        # runs printable_text first; the check is kept separate here so both fields stay independent
        f"common={int(s.casefold() in COMMON_PASSWORDS)}"
    )
    return out.encode()


crossfuzz.fuzz(target)
