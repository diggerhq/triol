#!/usr/bin/env python3
"""Grade the negative control: baseline vs planted-bug results.tsv.
Pass when every cache_* test is PASS in the baseline and FAIL with the bug,
and no other test changes status."""
import sys


def load(p):
    with open(p) as fh:
        rows = [l.rstrip("\n").split("\t") for l in fh][1:]
    return {r[0]: r[1] for r in rows}


base, bug = load(sys.argv[1]), load(sys.argv[2])
bad = 0
cache = sorted(n for n in base if n.startswith("cache_"))
if not cache:
    print("negative: no cache_* tests"); sys.exit(1)
for n in sorted(base):
    b, p = base[n], bug.get(n, "MISSING")
    if n.startswith("cache_"):
        ok = b == "PASS" and p == "FAIL"
    else:
        ok = b == p
    print("%-6s %-32s baseline %-11s planted %s" % ("ok" if ok else "BAD", n, b, p))
    bad += not ok
if bad:
    print("FAIL negative: planted method-cache bug not caught as expected (%d)" % bad); sys.exit(1)
print("PASS negative: planted method-cache bug caught by %d cache tests" % len(cache))
