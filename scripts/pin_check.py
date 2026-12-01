"""Check the Docker base image pins: does each digest exist, is it still the tag's build?

    python3 scripts/pin_check.py

Reads every `image:tag@sha256:...` in the Dockerfiles and asks the registry (through
`docker buildx imagetools inspect`, which needs network and a running Docker):
  - the pinned digest must exist (else the Dockerfile cannot build): exit status 1;
  - the tag may have moved on to a newer build: reported as STALE, exit status 0 (a
    pin is meant to stand still; updating it is a deliberate step, see the Dockerfile
    comments).
Run it now and then, or before a release.
"""

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DOCKERFILES = ["backend/Dockerfile", "ai-service/Dockerfile", "frontend/Dockerfile"]
PIN = re.compile(r"(?:FROM|--from=)\s*(\S+?:\S+?)@(sha256:[0-9a-f]{64})")


def digest_of(reference: str) -> str | None:
    result = subprocess.run(
        [
            "docker",
            "buildx",
            "imagetools",
            "inspect",
            reference,
            "--format",
            "{{.Manifest.Digest}}",
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    return result.stdout.strip() if result.returncode == 0 else None


def pins() -> dict[tuple[str, str], list[str]]:
    """Each (tag, digest) pin, with the Dockerfiles that use it."""
    found: dict[tuple[str, str], list[str]] = {}
    for name in DOCKERFILES:
        for tag, digest in PIN.findall((ROOT / name).read_text()):
            found.setdefault((tag, digest), []).append(name)
    return found


def main() -> int:
    broken = False
    for (tag, digest), files in pins().items():
        where = ", ".join(files)
        if digest_of(f"{tag}@{digest}") is None:
            print(
                f"BROKEN  {tag}@{digest[:19]}...  the digest was not found  ({where})"
            )
            broken = True
            continue
        now = digest_of(tag)
        if now is None:
            print(f"UNKNOWN {tag}  the registry could not be asked  ({where})")
        elif now == digest:
            print(f"CURRENT {tag}  ({where})")
        else:
            print(f"STALE   {tag}  the tag is now {now[:19]}...  ({where})")
    return 1 if broken else 0


if __name__ == "__main__":
    sys.exit(main())
