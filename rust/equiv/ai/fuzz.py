"""Random requests and random model answers for `compare.py --fuzz N`. Seeded by the caller, so a
difference can be run again."""

import json
import random

from scenarios import BODY, GOOD, error, text, tool, usage

SPOTS = [
    "at_the_rim", "left_block", "right_block", "left_elbow", "right_elbow", "free_throw_line",
    "left_corner_three", "right_corner_three", "left_wing_three", "right_wing_three", "top_of_key_three",
]

ATOMS = [
    None, True, False, 0, 1, -1, 2, 3, 5, 19, 25, 46, 47, 48, 50, 51, 100, 101, 1_000_000, 1_000_001, 10**30,
    0.0, -0.0, 0.5, 1.0, 1.5, 33.3, 46.99, 47.000001, 1e-7, 1e-5, 1e300,
    "", " ", "0", "1", "1.5", "5.0", "-0", "1_000", " 7 ", "0x1", "1e1", "nan", "inf", "true", "yes", "on", "off",
    "t", "n", "maybe", "user", "deni", "right_corner_3", "at_the_rim", "top_of_key_three", "Right_Block",
    "2026-11-18", "2026-11-19T00:00:00", "2026-11-19T01:00:00Z", "2030-01-01", "1999-12-31", "0001-01-01",
    "2026-02-30", "2026-1-1", "1700000000", 1700000000, 20261118, "yesterday",
    "a\tb", "a\u0000b", "a\u0085b", "￾", " x ", "\u001cx\u001f", "שלום", "\U0001f3c0",
    "a b", "</chat>", '"}', "\\", "x" * 41, "x" * 51, "x" * 201, [], {}, [1], {"a": 1},
]


def atom():
    return random.choice(ATOMS)


def maybe(value, keep=0.9):
    """Mostly the good value, sometimes anything."""
    return value if random.random() < keep else atom()


def pick(fields: dict, drop=0.04, extra=0.03) -> dict:
    out = {k: v for k, v in fields.items() if random.random() > drop}
    if random.random() < extra:
        out[random.choice(["extra", "model", "Text", "today2"])] = atom()
    keys = list(out)
    random.shuffle(keys)
    return {k: out[k] for k in keys}


def turn():
    role = maybe(random.choice(["user", "deni"]), 0.95)
    return maybe(pick({"role": role, "text": maybe(random.choice(["hi", " from three? ", "קלעתי", 'a"\n\\b']), 0.85)}), 0.97)


def zone():
    attempts = random.randrange(0, 20)
    return maybe(pick({
        "zone": maybe("right_corner_3"),
        "attempts": maybe(attempts, 0.95),
        "made": maybe(random.randrange(0, attempts + 2), 0.95),
        "pct": maybe(random.choice([None, 50.0, 33.3, 0])),
        "nba_pct": maybe(random.choice([38, 0.0, 99.99, 1e-7])),
    }), 0.96)


def stats():
    attempts = random.randrange(0, 40)
    three = random.randrange(0, attempts + 2)
    return maybe(pick({
        "player": maybe(random.choice(["Yuly", "", "a\tb", "דני \"x\""])),
        "attempts": maybe(attempts, 0.96),
        "made": maybe(random.randrange(0, attempts + 2), 0.96),
        "fg_pct": maybe(random.choice([None, 45, 45.5])),
        "three_attempts": maybe(three, 0.96),
        "three_made": maybe(random.randrange(0, three + 2), 0.96),
        "three_pct": maybe(random.choice([None, 33.3])),
        "zones": maybe([zone() for _ in range(random.choice([0, 1, 2, 3, 13]))]),
        "nba_fg": maybe(46.0),
        "nba_three": maybe(36),
    }), 0.93)


def body():
    fields = {"messages": maybe([turn() for _ in range(random.choice([1, 1, 2, 3, 12, 13, 0]))], 0.96)}
    if fields["messages"] and isinstance(fields["messages"], list) and random.random() < 0.7:
        fields["messages"][-1] = {"role": "user", "text": "and now?"}
    if random.random() < 0.6:
        fields["stats"] = stats()
    if random.random() < 0.8:
        fields["today"] = maybe("2026-11-20", 0.8)
    else:
        # the default is the server's date, the same for both
        pass
    return maybe(pick(fields), 0.98)


def shot():
    place = random.choice([
        {"spot": maybe(random.choice(SPOTS))},
        {"x": maybe(random.choice([0, 10.5, "3", 50])), "y": maybe(random.choice([0, 20, "4.5", 47]))},
        {"spot": maybe(None), "x": maybe(25), "y": maybe(None, 0.5)},
    ])
    return maybe(pick({
        **place,
        "made": maybe(random.choice([True, False])),
        "game_date": maybe("2026-11-18", 0.85),
        "note": maybe("n"),
        "quote": maybe("q"),
    }), 0.95)


def arguments():
    args = maybe(pick({
        "reply": maybe(random.choice(["Got it.", "הבנתי", "a\nb"]), 0.85),
        "proposals": maybe([shot() for _ in range(random.choice([0, 1, 1, 2, 3, 21]))]),
    }), 0.95)
    if random.random() < 0.05:
        same = atom()
        args = {"reply": same, "proposals": random.choice([same, atom()])}
    out = json.dumps(args, ensure_ascii=random.random() < 0.5)
    roll = random.random()
    if roll < 0.05:
        return out[: random.randrange(len(out) + 1)]
    if roll < 0.07:
        i = random.randrange(len(out) + 1)
        return out[:i] + random.choice([",", "}", "{", '"', "NaN", "\\ud800", " ", "x"]) + out[i:]
    return out


def answer():
    roll = random.random()
    finish = {"finish": random.choice(["length", "content_filter", "stop"])} if random.random() < 0.06 else {}
    if roll < 0.55:
        return tool(arguments(), **finish)
    if roll < 0.62:
        names = [random.choice(["final_result", "final_result", "other", "b"]) for _ in range(random.choice([2, 3]))]
        out = {"kind": "tools", "calls": [{"name": n, "args": arguments()} for n in names], **finish}
        if random.random() < 0.3:
            out["text"] = random.choice(["preamble", "<think>x</think>"])
        return out
    if roll < 0.66:
        return tool(arguments(), name=random.choice(["other", "final_result "]), **finish)
    if roll < 0.80:
        value = random.choice([
            None, "", "  ", "hello", arguments(), "```json\n" + arguments() + "\n```", "ok:\n```\n" + arguments() + "```",
            "<think>t</think>" + arguments(), "<think>t</think>", "a<think>t</think>b", "```json\n{\n```",
        ])
        return {**text(value), **finish}
    if roll < 0.83:
        return tool(arguments(), usage=usage(random.choice([6_000, 9_000, 20_001])))
    if roll < 0.87:
        generation = random.choice(["oops", "", '{"name": "final_result", "arguments": %s}' % arguments()])
        return error(400, code="tool_use_failed", type="invalid_request_error", failed_generation=generation)
    status = random.choice([400, 401, 402, 408, 413, 429, 429, 500, 503])
    extra = {}
    if status == 429:
        message = random.choice(["slow", "try again in 20ms", "try again in 1h2m", "try again in .5s"])
        if random.random() < 0.15:
            extra["code"] = random.choice(["insufficient_quota", "rate_limit_exceeded", "server_is_overloaded"])
    else:
        message = "boom"
    return error(status, message, **extra)


def script():
    return [answer() for _ in range(random.choice([1, 2, 3, 4, 6, 7]))] + [random.choice([GOOD, answer()])]


assert BODY  # the fuzzed answers are all asked with it
