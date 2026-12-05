"""The Rust `pyjson` parser against Python's own `json.loads`: same value, or same error message
and position, for valid documents, for broken ones, and for random JSON-looking text.

Run like test_core_equiv.py (see run_gate.sh)."""

import json
import math
import os
import struct

import hoops_core_py as rs
from hypothesis import HealthCheck, given, settings
from hypothesis import strategies as st

EXAMPLES = int(os.getenv("HYP_EXAMPLES", "20000"))
PROFILE = settings(max_examples=EXAMPLES, deadline=None, derandomize=True, suppress_health_check=list(HealthCheck))


def canon(v) -> str:
    if v is None:
        return "N"
    if v is True:
        return "T"
    if v is False:
        return "F"
    if isinstance(v, int):
        return f"i{v}"
    if isinstance(v, float):
        return "fnan" if math.isnan(v) else f"f{struct.unpack('<Q', struct.pack('<d', v))[0]:016x}"
    if isinstance(v, str):
        return "s" + ".".join(f"{ord(c):x}" for c in v)
    if isinstance(v, list):
        return "[" + ",".join(canon(x) for x in v) + "]"
    return "{" + ",".join(f"{canon(k)}:{canon(x)}" for k, x in v.items()) + "}"


def py_loads(text: str):
    try:
        return ("ok", canon(json.loads(text)), 0)
    except json.JSONDecodeError as e:
        return ("err", e.msg, e.pos)
    except ValueError:
        # an integer of more than 4300 digits: not a JSONDecodeError, FastAPI answers its generic 400
        return ("err", "ValueError", 0)


def rust_loads(text: str):
    return rs.json_loads([ord(c) for c in text])


# --- inputs --------------------------------------------------------------------------------

KEYS = st.text(alphabet=st.characters(blacklist_categories=["Cs"]), max_size=6)
SCALARS = st.one_of(
    st.none(), st.booleans(), st.integers(-(10**30), 10**30),
    st.floats(allow_nan=True, allow_infinity=True),
    st.text(max_size=12),  # may hold lone surrogates: dumps() escapes them
)
DOCS = st.recursive(SCALARS, lambda c: st.one_of(st.lists(c, max_size=4), st.dictionaries(KEYS, c, max_size=4)), max_leaves=12)
ALPHABET = list('{}[]",:0123456789.eE+-tfnuNaIy \t\n\r\\/xabcdefABCDEF\x00\x1f') + ["\ud800", "\udc00", "é", " "]
NOISE = st.text(alphabet=st.sampled_from(ALPHABET), max_size=24)


@st.composite
def mutated(draw):
    """A valid document with a few characters inserted, deleted or replaced."""
    text = json.dumps(draw(DOCS), ensure_ascii=draw(st.booleans()), indent=draw(st.sampled_from([None, 1, 2])))
    for _ in range(draw(st.integers(0, 3))):
        i = draw(st.integers(0, len(text)))
        kind = draw(st.sampled_from(["ins", "del", "rep"]))
        ch = draw(st.sampled_from(ALPHABET))
        if kind == "ins":
            text = text[:i] + ch + text[i:]
        elif kind == "del":
            text = text[:i] + text[i + 1 :]
        else:
            text = text[:i] + ch + text[i + 1 :]
    return text


@PROFILE
@given(DOCS.map(lambda d: json.dumps(d, ensure_ascii=False)))
def test_valid_documents_ensure_ascii_off(text):
    assert rust_loads(text) == py_loads(text)


@PROFILE
@given(DOCS.map(lambda d: json.dumps(d)))
def test_valid_documents_escaped(text):
    assert rust_loads(text) == py_loads(text)


@PROFILE
@given(mutated())
def test_broken_documents(text):
    assert rust_loads(text) == py_loads(text)


@PROFILE
@given(NOISE)
def test_random_json_looking_text(text):
    assert rust_loads(text) == py_loads(text)


@PROFILE
@given(st.integers(4290, 4310), st.booleans())
def test_integers_near_the_4300_digit_limit(digits, negative):
    text = ("-" if negative else "") + "9" * digits
    assert rust_loads(text) == py_loads(text)
    assert rust_loads(f"[{text}, 1.5]") == py_loads(f"[{text}, 1.5]")


def test_known_cases():
    for text in ['', ' ', 'NaN', '-Infinity', '[1,]', '{"a":1,"a":2}', '"\\ud800"', '"\\ud83d\\ude00"', '01', '1.', '-',
                 '{"a" 1}', '"abc', '"a\nb"', '"\\x"', '"\\u12G4"', '{"x": NaN, "y": 1e999}', '[1 2]', 'nul', 'true false']:
        assert rust_loads(text) == py_loads(text), text


@PROFILE
@given(st.binary(max_size=40))
def test_bytes_decoding_matches_surrogatepass(data):
    """json.loads(bytes) decodes UTF-8 with surrogatepass (and drops a BOM); anything else is an error."""
    try:
        want = [ord(c) for c in (data[3:] if data.startswith(b"\xef\xbb\xbf") else data).decode("utf-8", "surrogatepass")]
    except UnicodeDecodeError:
        want = None
    assert rs.json_decode_utf8(list(data)) == want
