#!/usr/bin/env python3
"""Only publish complete, stable sets under a fresh session's capture/."""
import json
import subprocess
import sys
from pathlib import Path

from build import ROOTS, digest, host


def verify(binary, expected):
    if binary.is_symlink() or digest(binary) != expected:
        raise ValueError(f"{binary.name}: sha256 mismatch")


def observe(binary, expected):
    verify(binary, expected)
    run = subprocess.run(["./" + binary.name], cwd=binary.parent, env={"LC_ALL": "C"},
                         stdin=subprocess.DEVNULL, capture_output=True, timeout=15)
    verify(binary, expected)
    if run.returncode or run.stderr:
        raise ValueError(f"{binary.name}: status {run.returncode}, stderr {run.stderr[:512]!r}")
    data = run.stdout.replace(b"\r\n", b"\n")
    if not data.strip() or len(data) > 1024 or not data.endswith(b"\n") or any(
            c != 10 and not 32 <= c <= 126 for c in data):
        raise ValueError(f"{binary.name}: invalid transcript")
    return data.decode("ascii")


def capture(session):
    manifest = json.loads((session / "build.json").read_text())
    profile = "mac" if sys.platform == "darwin" else "linux-dry-run"
    if (manifest["v"] != 0 or manifest["host"] != host() or manifest["profile"] != profile
            or set(manifest["probes"]) != set(ROOTS)):
        raise ValueError("wrong session profile or root set")
    target = session / "capture"
    if target.exists():
        raise FileExistsError(target)
    records = {}
    for root in ROOTS:
        sha = manifest["probes"][root]["sha256"]
        first = observe(session / root, sha)
        if first != observe(session / root, sha):
            raise ValueError(f"{root}: unstable stdout")
        records[root] = f"v=0 profile={profile} ticket={root} sha256={sha}\n{first}"
    for root in ROOTS:
        verify(session / root, manifest["probes"][root]["sha256"])
    staging = session / ".pending"
    staging.mkdir()
    for root, text in records.items():
        (staging / (root + ".txt")).write_text(text, encoding="ascii")
    staging.rename(target)
    print(f"{profile}: {len(records)} stable transcripts in {target}")


if __name__ == "__main__":
    try:
        capture(Path(sys.argv[1]).resolve())
    except (OSError, ValueError, subprocess.TimeoutExpired) as exc:
        sys.exit(str(exc))
