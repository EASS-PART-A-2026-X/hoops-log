"""Check the Docker base image pins: does each digest exist, is it still current?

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


class RegistryUnreachable(Exception):
    """The registry or docker could not be asked: not the same as a missing digest."""


def digest_of(reference: str) -> str | None:
    """The digest the registry has for this reference, None when it says it has none."""
    command = ["docker", "buildx", "imagetools", "inspect", reference]
    command += ["--format", "{{.Manifest.Digest}}"]
    try:
        result = subprocess.run(command, capture_output=True, text=True, check=False)
    except OSError as error:  # no docker command
        raise RegistryUnreachable(str(error)) from error
    if result.returncode == 0:
        return result.stdout.strip()
    # "not found" is an answer; anything else (network, login, a stopped daemon) is not
    if re.search(
        r"not found|manifest unknown|no such manifest", result.stderr, re.IGNORECASE
    ):
        return None
    raise RegistryUnreachable(result.stderr.strip()[-200:] or "docker failed")


def pins() -> dict[tuple[str, str], list[str]]:
    """Each (tag, digest) pin, with the Dockerfiles that use it."""
    found: dict[tuple[str, str], list[str]] = {}
    for name in DOCKERFILES:
        for tag, digest in PIN.findall((ROOT / name).read_text()):
            found.setdefault((tag, digest), []).append(name)
    return found


def main() -> int:
    found = pins()
    if not found:
        print("NO PINS found in the Dockerfiles: has the format changed?")
        return 1
    failed = False
    for (tag, digest), files in found.items():
        where = ", ".join(files)
        try:
            exists = digest_of(f"{tag}@{digest}") is not None
            now = digest_of(tag) if exists else None
        except RegistryUnreachable as error:
            print(f"UNKNOWN {tag}  the registry could not be asked: {error}  ({where})")
            failed = True  # a check that could not run is not a pass
            continue
        if not exists:
            print(f"BROKEN  {tag}@{digest[:19]}...  digest not found  ({where})")
            failed = True
        elif now is None:
            print(f"UNKNOWN {tag}  the tag was not found  ({where})")
        elif now == digest:
            print(f"CURRENT {tag}  ({where})")
        else:
            print(f"STALE   {tag}  the tag is now {now[:19]}...  ({where})")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
