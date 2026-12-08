"""The Rust field checks against pydantic itself, on the same JSON values.

Floats, bools, dates and the note rule are compared as the API's models use them (the real
`ShotCreate` fields), so what the Rust server accepts and refuses is what FastAPI accepts and
refuses. Values come from JSON documents and from number-like and date-like text."""

import json
import math
import os
import struct
import unicodedata
from datetime import date

import hoops_core_py as rs
from hypothesis import HealthCheck, given, settings
from hypothesis import strategies as st
from pydantic import TypeAdapter, ValidationError

from app.models import Note, ShotCreate

EXAMPLES = int(os.getenv("HYP_EXAMPLES", "20000"))
PROFILE = settings(max_examples=EXAMPLES, deadline=None, derandomize=True, suppress_health_check=list(HealthCheck))

FLOAT = TypeAdapter(float)
BOOL = TypeAdapter(bool)
DATE = TypeAdapter(date)
NOTE = TypeAdapter(Note)
X_FIELD = ShotCreate.model_fields["x"]


def cps(text: str):
    return [ord(c) for c in text]


def bits(f: float) -> str:
    return "nan" if math.isnan(f) else f"{struct.unpack('<Q', struct.pack('<d', f))[0]:016x}"


def error_type(adapter, value):
    try:
        return True, adapter.validate_python(value)
    except ValidationError as e:
        return False, e.errors()[0]["type"]


# values: whole JSON documents, plus text that looks like numbers, bools and dates
JSON = st.recursive(
    st.one_of(st.none(), st.booleans(), st.integers(-(10**25), 10**25), st.floats(allow_nan=True, allow_infinity=True), st.text(max_size=12)),
    lambda c: st.one_of(st.lists(c, max_size=2), st.dictionaries(st.text(max_size=3), c, max_size=2)),
    max_leaves=4,
)
NUMBERISH = st.text(alphabet="0123456789+-._eE infatyINFTY \t ٠１xX", max_size=10)
DATEISH = st.one_of(
    st.from_regex(r"[0-9]{4}-[0-9]{2}-[0-9]{2}([T ][0-9]{2}:[0-9]{2}(:[0-9]{2}(\.[0-9]{1,3})?)?(Z|[+-][0-9]{2}:[0-9]{2})?)?", fullmatch=True),
    st.from_regex(r"[0-9]{1,4}-[0-9]{1,2}-[0-9]{1,2}", fullmatch=True),
    st.text(alphabet="0123456789-:T Z+.", max_size=26),
    st.integers(-(10**13), 10**13),
    st.floats(-1e13, 1e13),
)
BOOLISH = st.one_of(st.sampled_from(["true", "True", "TRUE", "yes", "no", "on", "off", "y", "n", "t", "f", "1", "0", " true", "tru", "Y", "OFF", "ＴＲＵＥ"]), st.integers(-3, 3), st.floats(-2, 2))


def as_text(v):
    return json.dumps(v)


@PROFILE
@given(st.one_of(JSON, NUMBERISH))
def test_float_lax(v):
    ok, py = error_type(FLOAT, v)
    got = rs.validate_float(cps(as_text(v)))
    assert got == ((True, bits(py)) if ok else (False, py)), (v, got, py)


@PROFILE
@given(st.one_of(JSON, NUMBERISH, st.floats(-100, 100)))
def test_float_in_the_court_x_field(v):
    """Lax conversion and the le/ge limits together, as the model's `x` field (0 to 50)."""
    ok, py = error_type(TypeAdapter(X_FIELD.annotation).__class__ and TypeAdapter(__import__("typing").Annotated[float, *X_FIELD.metadata]), v)
    got = rs.validate_float_bounded(cps(as_text(v)), 0.0, 50.0)
    assert got == ((True, bits(py)) if ok else (False, py)), (v, got, py)


@PROFILE
@given(st.one_of(JSON, BOOLISH))
def test_bool_lax(v):
    ok, py = error_type(BOOL, v)
    got = rs.validate_bool(cps(as_text(v)))
    assert got == ((True, str(py).lower()) if ok else (False, py)), (v, got, py)


@PROFILE
# Known difference, not copied (rust/server/README.md): tiny negative fractions of a timestamp.
@given(st.one_of(JSON, DATEISH).filter(lambda v: not (isinstance(v, float) and -1e-6 < v < 0)))
def test_date_lax(v):
    ok, py = error_type(DATE, v)
    got = rs.validate_date(cps(as_text(v)))
    assert got == ((True, py.isoformat()) if ok else (False, py)), (v, got, py)


NOTEISH = st.one_of(JSON, st.text(max_size=30), st.text(alphabet=st.sampled_from(list(" \t\n\x07￾\ud800é😀x")), max_size=210))


@PROFILE
@given(NOTEISH)
def test_note(v):
    ok, py = error_type(NOTE, v)
    # the model strips whitespace first (str_strip_whitespace on ShotCreate), so compare through the model
    try:
        shot = ShotCreate.model_validate({"x": 1, "y": 1, "made": True, "note": v})
        want = (True, ".".join(f"{ord(c):x}" for c in shot.note))
    except ValidationError as e:
        errs = [x for x in e.errors() if x["loc"] == ("note",)]
        want = (False, errs[0]["type"]) if errs else None
    assert want is not None
    got = rs.validate_note(cps(as_text(v)))
    assert got == want, (v, got, want)


# --- float text (what json.dumps writes), integers from path/query text, email addresses ----------

from typing import Annotated  # noqa: E402

from pydantic import EmailStr, Field  # noqa: E402
from pydantic import StringConstraints  # noqa: E402

REAL_FLOATS = st.one_of(
    st.floats(allow_nan=False, allow_infinity=False),
    st.floats(1e-7, 1e-3), st.floats(1e14, 1e18), st.integers(-10**20, 10**20).map(float),
    st.sampled_from([0.0, -0.0, 1e16, 1e15, 9999999999999998.0, 0.0001, 0.00001, 1.5e-7, 123456789012345680.0, 5e-324, 1.7976931348623157e308]),
)


@PROFILE
@given(REAL_FLOATS)
def test_float_repr_is_python_repr(f):
    assert rs.float_repr(f) == repr(f)
    assert rs.float_repr(f) == json.dumps(f)


SHOT_ID = Annotated[int, Field(ge=1, le=2**31 - 1)]
INT_TEXT = st.one_of(
    st.integers(-5, 3 * 10**9).map(str),
    st.text(alphabet="0123456789+-._ \t\n ٣", max_size=12),
    st.sampled_from(["5.0", "5.00", "5.", ".5", "1_0", "1e2", " 7 ", "+7", "-0", "00", "9" * 30, "-" + "9" * 30]),
)


import re  # noqa: E402

# Known difference, not copied: pydantic reads some text starting with 0 and holding a minus ("0-0",
# "0-1", "00-0", "0_-0") as the integer 0.
INT_QUIRK = re.compile(r"0[0-9_.]*-.*")


@PROFILE
@given(INT_TEXT.filter(lambda t: not INT_QUIRK.fullmatch(t.strip())))
def test_int_from_path_text(text):
    ok, py = error_type(TypeAdapter(SHOT_ID), text)
    got = rs.validate_int_text(text, 1, 2**31 - 1)
    assert got == ((True, str(py)) if ok else (False, py)), (text, got, py)


EMAIL = TypeAdapter(Annotated[EmailStr, StringConstraints(to_lower=True)])
EMAILISH = st.one_of(
    st.from_regex(r"[A-Za-z0-9._+-]{1,12}@[A-Za-z0-9-]{1,8}(\.[A-Za-z0-9-]{1,8}){0,2}", fullmatch=True),
    st.text(alphabet=list("ab.@-_ <>\"é1ＡZ+") + ["\n", "\x00"], max_size=16),
    st.sampled_from(["a@b.com", "A@B.COM", " a@b.com ", "a@b", "Name <a@b.com>", "a@x.test", "a@x.local", "a@b.123", "a@123.com", "a@b..com", ".a@b.com", "a@-b.com", "a@b-.com"]),
)


@PROFILE
@given(EMAILISH)
def test_email_subset_matches_emailstr(text):
    ok, py = error_type(EMAIL, text)
    got = rs.validate_email(text)
    assert got == (py if ok else None), (text, got, py)


# Wider than EMAILISH: brackets, quotes, separators and long parts, to reach the rarer refusal reasons.
BROKEN_EMAILS = st.one_of(
    EMAILISH,
    st.text(alphabet=list("ab1.@-_ <>\"'\\()[],:;éＡ＠") + ["\t", "\x00", "\r"], max_size=14),
    st.builds(
        lambda local, label, labels, tld: f"{local}@{'.'.join([label] * labels)}.{tld}",
        st.sampled_from(["a", "a" * 64, "a" * 250, "é" * 130]),
        st.sampled_from(["b", "b" * 63, "b" * 64, "ab--c", "-b", "b-"]),
        st.integers(1, 5),
        st.sampled_from(["com", "c1", "test", "local", ""]),
    ),
    # decomposed letters, a combining mark in a name, characters that normalize to a period, long non-ASCII labels
    st.builds(
        lambda name, local, label, labels, dot, tld: f"{name}{local}@{'.'.join([label] * labels)}{dot}{tld}",
        st.sampled_from(["", "", "n <", "n\u0345 <", "é <"]),
        st.sampled_from(["a", "e\u0301", "é", "a" * 200]),
        st.sampled_from(["b", "é", "é" * 30, "é" * 40, "é" * 60, "e\u0301", "ü-ü"]),
        st.integers(1, 7),
        st.sampled_from([".", ".", "\uff0e", "\u3002", "\u2024", "\ufe52"]),
        st.sampled_from(["com", "é", "é1", "com>"]),
    ),
    st.sampled_from(["Ana <a..b@x.com>", "a@example.-com", "x <a@b.com> y", "<a@b.com", "a.b <c@d.com>", "a(b <c@d.com>",
                     "\"a\"@b.com", "\"a\"b@c.com", "a@[1.2.3.4]", "a@" + "b." * 1100 + "com"]),
)


@PROFILE
@given(BROKEN_EMAILS)
def test_email_refusal_reason(text):
    try:
        want = (True, EMAIL.validate_python(text))
    except ValidationError as e:
        want = (False, e.errors()[0]["msg"].removeprefix("value is not a valid email address: "))
    got = rs.check_email(text)
    # Known difference: Python names an unusual character (a mark, space or format character), Rust writes U+XXXX.
    if any(ord(c) > 127 and unicodedata.category(c)[0] in "MZC" for c in text) and not want[0]:
        got, want = got[0], want[0]
    assert got == want, (text, got, want)
