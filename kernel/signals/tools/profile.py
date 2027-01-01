#!/usr/bin/env python3
"""Grade a K03 guest transcript against the reference profile.

Usage: profile.py TRANSCRIPT [REFERENCE]
The transcript's `K03Q EL0` lines, minus those the profile leaves out (ITIMER_VIRTUAL,
EXC_CRASH), must equal the profile in order. Exit 0 pass, 1 fail.
"""
import os, re, sys

here = os.path.dirname(os.path.abspath(__file__))
log = open(sys.argv[1]).read().splitlines()
ref_path = sys.argv[2] if len(sys.argv) > 2 else os.path.join(here, "..", "reference", "mac-el0.txt")
ref = [l for l in open(ref_path).read().splitlines() if l and not l.startswith("#")]
target = next((m.group(1) for l in log for m in [re.search(r"K03Q LAYOUT .*target=(0x[0-9a-f]+)", l)] if m), None)
if target is None:
    print("PROFILE fail: no LAYOUT line"); sys.exit(1)
ref = [l.replace("<target>", target) for l in ref]
skip = ("K03Q EL0 setitimer_virtual", "K03Q EL0 server id=2405 exc=10 ")
got = [l for l in log if l.startswith("K03Q EL0 ") and not l.startswith(skip)]
if got != ref:
    for i, (g, r) in enumerate(zip(got + [""] * len(ref), ref + [""] * len(got))):
        if g != r:
            print(f"PROFILE fail: first divergence at EL0 line {i + 1}\n  reference: {r}\n  observed:  {g}")
            break
    sys.exit(1)
print(f"PROFILE pass: {len(ref)} EL0 observations match")
