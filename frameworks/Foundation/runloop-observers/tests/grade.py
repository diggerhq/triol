#!/usr/bin/env python3
"""Grade N03-1 trace outputs against the hand-derived reference.

usage: grade.py EXPECTED TRACE [TRACE...]

A trace passes only if (1) it equals EXPECTED line for line and (2) every event
ran in a mode it was added for. `common` resolves to the trace program's common
set, {default, tracking} (it makes tracking common, as AppKit does on the main
loop). Check (2) does not read EXPECTED, so a wrong reference cannot hide a block
or observer running in the wrong mode. One verdict line per failing trace, then
a summary; exit 0 only if all pass.
"""
import re
import sys

COMMON = {"default", "tracking"}
LINE = re.compile(r"^EV (.+?) run=(\S+) allowed=(\S+)$")


def mode_violations(lines):
    out = []
    for i, line in enumerate(lines, 1):
        m = LINE.match(line)
        if not m:
            out.append(f"line {i}: malformed {line!r}")
            continue
        what, run, allowed = m.groups()
        if allowed == "any":
            continue
        ok = set()
        for a in allowed.split(","):
            ok |= COMMON if a == "common" else {a}
        if run not in ok:
            out.append(f"line {i}: {what} ran in {run} mode, added for {allowed}")
    return out


def grade(expected, path):
    with open(path, encoding="utf-8", errors="replace") as f:
        got = f.read().splitlines()
    problems = mode_violations(got)
    if got != expected:
        for i in range(max(len(got), len(expected))):
            g = got[i] if i < len(got) else "<missing>"
            e = expected[i] if i < len(expected) else "<extra>"
            if g != e:
                problems.insert(0, f"first divergence at line {i + 1}: got {g!r}, expected {e!r}")
                break
    return problems


def main(argv):
    if len(argv) < 3:
        print(__doc__, file=sys.stderr)
        return 2
    with open(argv[1], encoding="utf-8") as f:
        expected = f.read().splitlines()
    bad = mode_violations(expected)
    if bad:
        print("FAIL reference itself violates modes: " + "; ".join(bad))
        return 1
    fails = 0
    for p in argv[2:]:
        problems = grade(expected, p)
        if problems:
            fails += 1
            print(f"FAIL {p}: " + " | ".join(problems))
    total = len(argv) - 2
    print(f"{'PASS' if not fails else 'FAIL'} {total - fails}/{total} traces match the reference")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
