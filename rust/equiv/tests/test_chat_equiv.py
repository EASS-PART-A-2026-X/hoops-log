"""The Rust chat checks against the real pydantic models of the backend (`app.routers.chat`).

Request bodies are built from valid pieces with values swapped for odd ones (wrong types, edge lengths, missing
and extra keys, huge and fractional numbers), then sent through `ChatRequest` and the Rust `chat::request`:
the errors must be the same list (type, path and message, in order) and, when it is valid, the JSON sent on to the AI
service must be identical text. The AI service's answers get the same treatment with `ChatReply`."""

import json
import os
from datetime import date

import hoops_core_py as rs
from hypothesis import HealthCheck, assume, given, settings
from hypothesis import strategies as st
from pydantic import ValidationError

from app.routers.chat import ChatReply, ChatRequest

EXAMPLES = int(os.getenv("HYP_EXAMPLES", "20000"))
PROFILE = settings(max_examples=EXAMPLES, deadline=None, derandomize=True, suppress_health_check=list(HealthCheck))


def cps(text: str):
    return [ord(c) for c in text]


def dumps(value) -> str:
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"))


# --- request bodies -----------------------------------------------------------------------------

ODD = st.one_of(
    st.none(), st.booleans(), st.integers(-3, 3), st.integers(10**6 - 1, 10**6 + 2), st.floats(allow_nan=True, allow_infinity=True),
    st.sampled_from(["", "  ", "x", "5", " 7 ", "5.0", "abc", "1_0", "user", "deni", "bot"]), st.lists(st.integers(0, 2), max_size=2),
    st.dictionaries(st.text(max_size=3), st.integers(0, 2), max_size=2),
)
TEXTS = st.one_of(
    st.sampled_from(["hi", "I took 3 threes", "  padded  ", "שלום", "x" * 2000, "x" * 2001, " " + "x" * 2000 + " ", "\x07bell", "\ud800", "tab\tok"]),
    st.text(max_size=12), ODD,
)
ROLES = st.one_of(st.sampled_from(["user", "user", "user", "deni"]), st.sampled_from(["bot", "User", ""]), ODD)
NUMS = st.one_of(st.integers(0, 40), st.sampled_from([0, 1, 5, 5.0, 5.5, "5", True, -1, 1000000, 1000001, None, 1e999, "x"]), ODD)
PCTS = st.one_of(st.floats(0, 100), st.sampled_from([0, 100, 100.5, -0.5, "50", None, True, "x"]), ODD)
ZONE_NAMES = st.one_of(st.sampled_from(["top_3", "paint", "a", "A", "a b", "", "z" * 40, "z" * 41, "é"]), ODD)


@st.composite
def maybe_drop(draw, d: dict, keys_required: list[str]):
    """Remove a required key now and then, add an unknown one now and then."""
    d = dict(d)
    for k in keys_required:
        if draw(st.integers(0, 14)) == 0:
            d.pop(k, None)
    if draw(st.integers(0, 14)) == 0:
        d[draw(st.sampled_from(["extra", "player", "zone"]))] = draw(ODD)
    return d


@st.composite
def turns(draw):
    t = {"role": draw(ROLES), "text": draw(TEXTS)}
    return draw(maybe_drop(t, ["role", "text"]))


@st.composite
def zones(draw):
    z = {"zone": draw(ZONE_NAMES), "attempts": draw(NUMS), "made": draw(NUMS), "pct": draw(PCTS), "nba_pct": draw(PCTS)}
    if draw(st.booleans()):
        z.pop("pct")
    return draw(maybe_drop(z, ["zone", "attempts", "made", "nba_pct"]))


@st.composite
def stats(draw):
    s = {"attempts": draw(NUMS), "made": draw(NUMS), "three_attempts": draw(NUMS), "three_made": draw(NUMS), "nba_fg": draw(PCTS), "nba_three": draw(PCTS)}
    for opt, gen in [("player", TEXTS), ("fg_pct", PCTS), ("three_pct", PCTS)]:
        if draw(st.booleans()):
            s[opt] = draw(gen)
    if draw(st.booleans()):
        s["zones"] = draw(st.one_of(st.lists(zones(), max_size=14), ODD))
    return draw(maybe_drop(s, ["attempts", "made", "three_attempts", "three_made", "nba_fg", "nba_three"]))


GOOD_STATS = st.fixed_dictionaries({"attempts": st.just(10), "made": st.integers(0, 10), "three_attempts": st.integers(0, 10), "three_made": st.integers(0, 3), "nba_fg": st.just(46.5), "nba_three": st.just(36)})


@st.composite
def bodies(draw):
    messages = draw(st.one_of(st.lists(turns(), min_size=0, max_size=14), st.lists(st.fixed_dictionaries({"role": st.just("user"), "text": st.just("hi")}), min_size=1, max_size=3), ODD))
    b = {"messages": messages}
    if draw(st.booleans()):
        b["stats"] = draw(st.one_of(stats(), GOOD_STATS, ODD))
    if draw(st.booleans()):
        b["today"] = draw(st.one_of(st.sampled_from(["2026-12-05", "2026-02-30", "nope", None, 20261201]), ODD))
    return draw(maybe_drop(b, ["messages"]))


def py_request(body: dict):
    try:
        model = ChatRequest.model_validate(body, from_attributes=True)  # as FastAPI does
    except ValidationError as e:
        return [(x["type"], ".".join(str(p) for p in x["loc"]), x["msg"]) for x in e.errors()], None
    return [], dumps(model.model_dump(mode="json", exclude_none=True))


@PROFILE
@given(bodies())
def test_chat_request(body):
    # Known difference, not copied (rust/server/README.md): tiny negative fractions of a timestamp.
    today = body.get("today")
    assume(not (isinstance(today, float) and -1e-6 < today < 0))
    text = dumps(body) if "\ud800" not in json.dumps(body) else json.dumps(body)
    got = rs.chat_request(cps(text))
    want = py_request(json.loads(text))
    assert got == want, (text[:300], got, want)


# --- the AI service's answers ------------------------------------------------------------------------

PROPOSALS = st.fixed_dictionaries(
    {"x": st.one_of(st.floats(0, 50), ODD), "y": st.one_of(st.floats(0, 47), ODD), "made": st.one_of(st.booleans(), ODD), "game_date": st.one_of(st.sampled_from(["2026-12-05", "2026-12-06", "2999-01-01", "nope"]), ODD)},
    optional={"note": TEXTS, "quote": TEXTS, "zzz": ODD},
)
REPLIES = st.fixed_dictionaries(
    {"reply": st.one_of(st.sampled_from(["ok", "x" * 1500, "x" * 1501, "  spaced  ", "bell\x07", ""]), TEXTS), "proposals": st.one_of(st.lists(PROPOSALS, max_size=22), ODD), "model": st.one_of(st.sampled_from(["m", "m" * 100, "m" * 101]), ODD)},
    optional={"extra": ODD},
)


@PROFILE
@given(st.one_of(REPLIES, st.dictionaries(st.sampled_from(["reply", "proposals", "model"]), ODD, max_size=3)))
def test_chat_reply(body):
    text = json.dumps(body)
    ok, out = rs.chat_reply(cps(text), (date.today().year, date.today().month, date.today().day))
    try:
        model = ChatReply.model_validate_json(text)
        want = (True, dumps(json.loads(model.model_dump_json())))
    except ValidationError:
        want = (False, None)
    assert (ok, out) == want, (text[:300], (ok, out), want)
