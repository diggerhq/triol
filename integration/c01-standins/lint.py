"""Reject the test install name in source or binaries outside the two test trees."""
import argparse
import hashlib
import os
from pathlib import Path

NAME = b"@rpath/libtirol_c01_standin.dylib"
ALLOWED = {"integration/c01-standins", "qa/c01-chain"}

# Main 6b687f62 embeds the assignment three times. For the regression check
# tolerate exactly one identical line at each location, never an entire file.
BRIEF = "af1268cb455485472b977aded387e57a5332d70a995f8a436c0bb680b647fc90"
BASELINE = {
    "PLAN.md": BRIEF,
    "first-wave/next/F01-1-2.md": BRIEF,
    "planning/tasks.json": "73e685ec51826b4f54580eed67e771a1653002e12cc26817d8c9860d25386451",
}


def fail(error):
    raise error


def leaks(root, baseline):
    for folder, dirs, files in os.walk(root, onerror=fail):
        parent = Path(folder)
        dirs[:] = [d for d in dirs if d != ".git" and
                   (parent / d).relative_to(root).as_posix() not in ALLOWED]
        for filename in files:
            path = parent / filename
            rel = path.relative_to(root).as_posix()
            if filename == ".git" or path.is_symlink() or not path.is_file():
                continue
            expected = BASELINE.get(rel) if baseline else None
            with path.open("rb") as data:
                for number, line in enumerate(data, 1):
                    if NAME in line:
                        if expected and hashlib.sha256(line).hexdigest() == expected:
                            expected = None
                        else:
                            yield f"{rel}:{number}"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, nargs="?", default=Path(__file__).resolve().parents[2])
    parser.add_argument("--baseline", action="store_true", help="permit only the three exact brief lines")
    args = parser.parse_args()
    hits = list(leaks(args.root, args.baseline))
    for hit in hits:
        print(f"{hit}: forbidden stand-in install name")
    raise SystemExit(bool(hits))
