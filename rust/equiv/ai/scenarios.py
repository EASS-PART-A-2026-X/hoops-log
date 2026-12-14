"""What the fake Groq answers, case by case. Both AI services get the same script and must give the same
status and body, and must have asked the provider the same things."""

import json

BODY = {
    "messages": [{"role": "user", "text": "hit one from the right corner"}],
    "today": "2026-11-20",
}
SHOT = {"spot": "right_corner_three", "made": True, "game_date": "2026-11-18"}
GOOD_ARGS = {"reply": "Got it. Tap Save.", "proposals": [SHOT]}


def tool(args=GOOD_ARGS, **extra):
    return {"kind": "tool", "args": args, **extra}


def text(value):
    return {"kind": "text", "text": value}


def error(status, message="boom", headers=None, **fields):
    answer = {"kind": "error", "status": status, "message": message, **fields}
    if headers:
        answer["headers"] = headers
    return answer


GOOD = tool()


def shot(**changes):
    out = {**SHOT, **changes}
    return tool({"reply": "ok", "proposals": [{k: v for k, v in out.items() if v != "-"}]})


def usage(total):
    return {"prompt_tokens": total - 10, "completion_tokens": 10, "total_tokens": total}


FAILED = '{"name": "final_result", "arguments": {"reply": "from the error", "proposals": []}}'

SCRIPTS = {
    "good": [GOOD],
    "no proposals": [tool({"reply": "You shoot 45%."})],
    "feet": [shot(spot="-", x=10, y="3.5", made="yes", note="n", quote="q")],
    "extra fields ignored": [tool({"reply": "ok", "other": 1, "proposals": [{**SHOT, "z": 2}]})],
    "nulls with a spot": [shot(x=None, y=None)],
    "bad fields": [tool({"reply": "", "proposals": [{"made": "x", "game_date": "2030-01-01", "x": 99}]}), GOOD],
    "spot and feet": [shot(x=1, y=2), GOOD],
    "no place": [shot(spot="-"), GOOD],
    "only x": [shot(spot="-", x=1), GOOD],
    "unknown spot": [shot(spot="logo"), GOOD],
    "text too long": [tool({"reply": "a" * 1501}), GOOD],
    "control char": [tool({"reply": "a\u0001b"}), GOOD],
    "note null": [shot(note=None), GOOD],
    "too many": [tool({"reply": "r", "proposals": [SHOT] * 21}), GOOD],
    "proposals not a list": [tool({"reply": "r", "proposals": {}}), GOOD],
    "shot not an object": [tool({"reply": "r", "proposals": [1]}), GOOD],
    "args not an object": [tool("[1]"), GOOD],
    "args null": [tool("null"), GOOD],
    "args empty": [tool(""), GOOD],
    "bad json": [tool("{nope"), GOOD],
    "plain text": [text("hello"), GOOD],
    "text with json": [text('{"reply": "typed", "proposals": []}'), GOOD],
    "wrong tool": [tool({}, name="other"), GOOD],
    "empty": [text(None), GOOD],
    "empty string": [text(""), GOOD],
    "think only": [text("<think>hm</think>"), GOOD],
    "always bad": [tool({})],
    "always text": [text("hello")],
    "always empty": [text(None)],
    "mixed bad": [text("hello"), tool({}), tool({"reply": "third time", "proposals": []})],
    "length, broken args": [tool('{"reply":"a', finish="length")],
    "length, good args": [tool(finish="length")],
    "length, empty": [{**text(None), "finish": "length"}],
    "content filter": [{**text(None), "finish": "content_filter"}],
    "too many tokens": [tool(usage=usage(20_001))],
    "tokens at the limit": [tool(usage=usage(20_000))],
    "tool_use_failed": [error(400, code="tool_use_failed", type="invalid_request_error", failed_generation=FAILED)],
    "tool_use_failed text": [error(400, code="tool_use_failed", type="invalid_request_error", failed_generation="oops"), GOOD],
    "429 short": [error(429, "Please try again in 1.5s."), GOOD],
    "429 header": [error(429, "slow down", {"Retry-After": "1"}), GOOD],
    "429 header ms": [error(429, "slow down", {"retry-after-ms": "200"}), GOOD],
    "429 twice": [error(429, "Please try again in 100ms.")],
    "429 long": [error(429, "Please try again in 14m22.5s.")],
    "429 no wait": [error(429, "slow down")],
    "429 quota": [error(429, "Please try again in 1s.", code="insufficient_quota"), GOOD],
    "402": [error(402)],
    "408": [error(408)],
    "400": [error(400, "bad request"), GOOD],
    "401": [error(401, "Invalid API Key")],
    "413": [error(413, "too large")],
    "500": [error(500)],
    "503": [error(503)],
    "302": [error(302)],
    "tool then text then good": [tool({}), text("hello"), GOOD],
    "tool then empty then good": [tool({}), text(None), GOOD],
    "empty then text then good": [text(None), text("hello"), GOOD],
    "three unknown tools": [tool({}, name="other")],
    "unknown tool, bad args, good": [tool({}, name="other"), tool({}), GOOD],
    "unknown twice then good": [tool({}, name="a"), tool({}, name="b"), GOOD],
    "bad, bad, unknown": [tool({}), tool({}), tool({}, name="other"), GOOD],
    "two good calls": [{"kind": "tools", "calls": [{"args": {"reply": "first"}}, {"args": {"reply": "second"}}]}],
    "bad call then good call": [{"kind": "tools", "calls": [{"args": {}}, {"args": {"reply": "second"}}]}],
    "good call then bad call": [{"kind": "tools", "calls": [{"args": {"reply": "first"}}, {"args": {}}]}],
    "two bad calls": [{"kind": "tools", "calls": [{"args": {}}, {"args": "{x"}]}, GOOD],
    "unknown and good": [{"kind": "tools", "calls": [{"name": "other", "args": {}}, {"args": {"reply": "second"}}]}],
    "unknown and bad": [{"kind": "tools", "calls": [{"name": "other", "args": {}}, {"args": {}}]}, GOOD],
    "text and a good call": [{"kind": "tools", "text": "preamble", "calls": [{"args": {"reply": "from the call"}}]}],
    "text and a bad call": [{"kind": "tools", "text": "preamble", "calls": [{"args": {}}]}, GOOD],
    "fenced json text": [text('```json\n{"reply": "fenced"}\n```'), GOOD],
    "think then json": [text('<think>hm</think>{"reply": "after thinking"}'), GOOD],
    "spaces only": [text("   "), GOOD],
    "tokens over two calls": [tool({}, usage=usage(12_000)), tool(usage=usage(12_000))],
    "429 short after a repair": [tool({}), error(429, "try again in 100ms"), tool({}), GOOD],
    "three different unknown tools": [tool({}, name="a"), tool({}, name="b"), tool({}, name="c"), GOOD],
    "four different unknown tools": [tool({}, name="a"), tool({}, name="b"), tool({}, name="c"), tool({}, name="d"), tool({}, name="e"), tool({}, name="f"), tool({}, name="g")],
    "bad, bad, text": [tool({}), tool({}), text("hello"), GOOD],
    "text, text, bad": [text("a"), text("b"), tool({}), GOOD],
    "bad, bad, empty": [tool({}), tool({}), text(None), GOOD],
    "empty, empty, bad": [text(None), text(None), tool({}), GOOD],
    "unknown, unknown, bad, bad, good": [tool({}, name="a"), tool({}, name="a"), tool({}), tool({}), GOOD],
    "bad, unknown, bad, unknown, good": [tool({}), tool({}, name="a"), tool({}), tool({}, name="a"), GOOD],
    "two bad calls, three times": [{"kind": "tools", "calls": [{"args": {}}, {"args": {}}]}],
    "two same unknown calls": [{"kind": "tools", "calls": [{"name": "a", "args": {}}, {"name": "a", "args": {}}]}, tool({}, name="a"), GOOD],
    "unknown, unknown, text": [tool({}, name="a"), tool({}, name="b"), text("x"), GOOD],
    "unknown, bad, text": [tool({}, name="a"), tool({}), text("x"), GOOD],
    "two bad calls then text": [{"kind": "tools", "calls": [{"args": {}}, {"args": {}}]}, text("x"), GOOD],
    "bad and unknown then text": [{"kind": "tools", "calls": [{"name": "a", "args": {}}, {"args": {}}]}, text("x"), GOOD],
    "text, bad, bad": [text("x"), tool({}), tool({}), GOOD],
    "text, bad, text": [text("x"), tool({}), text("y"), GOOD],
    "unknown, text, text": [tool({}, name="a"), text("x"), text("y"), GOOD],
    "length, args the schema refuses": [tool({}, finish="length"), GOOD],
    "length, broken text": [{**text('{"reply": "a'), "finish": "length"}, GOOD],
    "length, broken args then good text": [{"kind": "tools", "calls": [{"args": "{x"}], "finish": "length"}, GOOD],
    "content filter, good args": [tool(finish="content_filter")],
    "fence without language": [text('```\n{"reply": "f"}\n```'), GOOD],
    "fence with words around": [text('here:\n```json\n{"reply": "f"}\n```\nbye'), GOOD],
    "brace inside words": [text('here {"reply": "f"} bye'), GOOD],
    "think unclosed": [text('<think>hm {"reply": "u"}'), GOOD],
    "text after think": [text('<think>hm</think> hello'), GOOD],
    "good call after an unknown one that is out of retries": [tool({}, name="a"), tool({}, name="a"), {"kind": "tools", "calls": [{"name": "a", "args": {}}, {"args": {"reply": "wins"}}]}],
    "good call after a bad one that is out of retries": [tool({}), tool({}), {"kind": "tools", "calls": [{"args": {}}, {"args": {"reply": "too late"}}]}, GOOD],
    "a very big number": [shot(made=10**30), GOOD],
    "good call before an unknown one that is out of retries": [tool({}, name="a"), tool({}, name="a"), {"kind": "tools", "calls": [{"args": {"reply": "wins"}}, {"name": "a", "args": {}}]}],
    "recovered call with the wrong kinds": [error(400, code="tool_use_failed", type="invalid_request_error", failed_generation='{"name": "final_result", "arguments": {"reply": "r", "proposals": [1]}}'), error(400, code="tool_use_failed", type="invalid_request_error", failed_generation='{"name": "final_result", "arguments": {"reply": "r", "proposals": {}}}'), GOOD],
    "fenced broken json": [text('```json\n{"reply": {1}\n```'), GOOD],
    "good call before a bad one that is out of retries": [tool({}), tool({}), {"kind": "tools", "calls": [{"args": {"reply": "wins"}}, {"args": {}}]}],
    "a date too big to be a number": [shot(game_date=10**30), GOOD],
}

SCRIPTS["every named place"] = [tool({"reply": "r", "proposals": [{**SHOT, "spot": name} for name in (
    "at_the_rim", "left_block", "right_block", "left_elbow", "right_elbow", "free_throw_line",
    "left_corner_three", "right_corner_three", "left_wing_three", "right_wing_three", "top_of_key_three")]})]


# the same refused value in two places is sent back to the model once
for name, reply, proposals in (("the same", -1, -1), ("equal across kinds", 1, True), ("zero and false", 0, False), ("different", 1, 2)):
    refused = {"reply": reply, "proposals": proposals}
    SCRIPTS[f"two wrong values, {name}"] = [tool(refused), GOOD]
    SCRIPTS[f"two wrong values in text, {name}"] = [text(json.dumps(refused)), GOOD]


# a reply cut off by the token limit, with the broken arguments in different places
for name, calls in (
    ("unknown tool", [("a", "{x")]),
    ("output then unknown", [("final_result", "{x"), ("a", "{x")]),
    ("unknown then output", [("a", "{x"), ("final_result", "{x")]),
    ("broken then whole", [("final_result", "{x"), ("final_result", "{}")]),
    ("whole then broken", [("final_result", "{}"), ("final_result", "{x")]),
    ("good then broken", [("final_result", '{"reply": "won"}'), ("final_result", "{x")]),
):
    calls_made = [{"name": n, "args": a} for n, a in calls]
    SCRIPTS[f"cut off: {name}"] = [{"kind": "tools", "calls": calls_made, "finish": "length"}, GOOD]


def raw(body, **extra):
    return {"kind": "raw", "body": body, **extra}


# a provider that answers nonsense with a 200, or an error that is not JSON
BROKEN = {
    "not JSON": [raw("<html>oops</html>"), GOOD],
    "an empty object": [raw("{}"), GOOD],
    "no choices": [raw('{"id": "x", "object": "chat.completion", "created": 1, "model": "m", "choices": []}'), GOOD],
    "an error page": [raw("<html>bad gateway</html>", status=502, type="text/html"), GOOD],
    "a 429 page": [raw("try again in 100ms", status=429, type="text/plain"), GOOD],
}

# slower: these wait for the 30 s call limit and the 60 s request limit (`--slow`)
SLEEP = {"kind": "sleep", "seconds": 33}
SLOW = [
    ("one", "a call over 30 s", [SLEEP, GOOD]),
    ("chain", "the first model over 30 s", [SLEEP, GOOD]),
    ("chain", "both models over 30 s", [SLEEP, SLEEP, GOOD]),
]

# other ways to send the request: (name, extra arguments of the call)
HTTP = {
    "text/plain": {"headers": {"Content-Type": "text/plain"}},
    "a +json type": {"headers": {"Content-Type": "application/vnd.x+json; charset=utf-8"}},
    # far deeper than any real body; past a few thousand levels Python cannot echo it back and answers 500,
    # this server 422 (rust/ai-service/README.md)
    "some nesting": {"raw": b"[" * 100 + b"]" * 100},
    "deep nesting": {"raw": b"[" * 100_000},
    "a huge number": {"raw": b'{"messages": ' + b"1" * 5000 + b"}"},
    "not UTF-8": {"raw": b'{"messages": "\xff"}'},
    "null": {"raw": b"null"},
}


# the request itself: what is refused before any model is asked
TURN = {"role": "user", "text": "hi"}
STATS = {
    "player": "Yu ly \"x\"", "attempts": 40, "made": 18, "fg_pct": 45, "three_attempts": 12, "three_made": 4,
    "three_pct": 33.3, "nba_fg": 46.0, "nba_three": 1e-7,
    "zones": [{"zone": "right_corner_3", "attempts": 6, "made": 3, "nba_pct": -0.0}],
}
BODIES = {
    "plain": BODY,
    "stats": {**BODY, "stats": STATS, "messages": [TURN, {"role": "deni", "text": "yo"}, {"role": "user", "text": " שלום\n\t\" \\ "}]},
    "stats null": {**BODY, "stats": None},
    "no today": {"messages": [TURN]},
    "today null": {"messages": [TURN], "today": None},
    "today bad": {"messages": [TURN], "today": "tomorrow"},
    "empty body": {},
    "not an object": [1],
    "no messages": {"messages": []},
    "13 messages": {"messages": [TURN] * 13},
    "last is deni": {"messages": [{"role": "deni", "text": "x"}]},
    "extra": {**BODY, "player": "x"},
    "blank text": {"messages": [{"role": "user", "text": "   "}]},
    "long text": {"messages": [{"role": "user", "text": "a" * 2001}]},
    "bad role": {"messages": [{"role": "system", "text": "a"}]},
    "made over attempts": {**BODY, "stats": {**STATS, "made": 99}},
    "bad zone": {**BODY, "stats": {**STATS, "zones": [{"zone": "A B", "attempts": -1, "made": 0, "nba_pct": 101, "q": 1}]}},
}
