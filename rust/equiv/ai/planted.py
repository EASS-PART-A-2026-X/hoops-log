"""Can the comparison fail? Plant one bug at a time in the Rust AI service and require it to be caught.

    ai-service/.venv/bin/python planted.py

The source file is put back after each bug, also when something goes wrong."""

import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
RUST = HERE.parents[1]
SRC = RUST / "ai-service" / "src"

BUGS = [
    ("one repair too many", "agent.rs", "const RETRIES: usize = 2;", "const RETRIES: usize = 3;"),
    ("one call too many", "agent.rs", "const REQUEST_LIMIT: usize = 6;", "const REQUEST_LIMIT: usize = 7;"),
    ("token limit off by one", "agent.rs", "> TOKEN_LIMIT", ">= TOKEN_LIMIT"),
    ("a spot moved a foot", "output.rs", '("right_block", 32.0, 6.0)', '("right_block", 32.0, 7.0)'),
    ("the frame note every time", "agent.rs", "framed = true;", "framed = false;"),
    ("a quota is waited out", "provider.rs", "        return Failure::Quota;\n", "        return Failure::RateLimit { wait: Some(0.1) };\n"),
    ("a space lost in the prompt", "request.rs", '"{\\"role\\": "', '"{\\"role\\":"'),
    ("a timeout called broken", "provider.rs", "408 => Failure::Timeout,", "408 => Failure::Other,"),
]


def main() -> int:
    env = {**os.environ, "PATH": f"{Path.home()}/.cargo/bin:{Path.home()}/.local/bin:{os.environ['PATH']}"}
    build = ["cargo", "build", "-q", "-p", "hoops_ai"]
    missed = []
    for name, file, good, bad in BUGS:
        path = SRC / file
        original = path.read_text()
        assert original.count(good) == 1, f"{name}: the text to change is not there exactly once"
        try:
            path.write_text(original.replace(good, bad))
            subprocess.run(build, cwd=RUST, env=env, check=True)
            result = subprocess.run(
                [sys.executable, str(HERE / "compare.py"), "--rust", str(RUST / "target/debug/hoops_ai")],
                capture_output=True,
                text=True,
            )
        finally:
            path.write_text(original)
        caught = sum(line.startswith("DIFFERENT") for line in result.stdout.splitlines())
        print(f"{name:32} {'caught: ' + str(caught) + ' cases' if caught else 'MISSED'}", flush=True)
        if not caught:
            missed.append(name)
    subprocess.run(build, cwd=RUST, env=env, check=True)
    print(f"{len(BUGS) - len(missed)} of {len(BUGS)} planted bugs caught")
    return 1 if missed else 0


if __name__ == "__main__":
    sys.exit(main())
