#!/usr/bin/env python3
"""Compare a layout dump against the reference: run fonts, directions, string ranges,
glyph ids and string indices exactly; positions, advances and width within 1/64 pt.
usage: compare.py <reference.json> <observed.json>; exit 0 only if every case passes."""
import json, sys

TOL = 1 / 64

def check(ref, obs):
    if len(ref["runs"]) != len(obs["runs"]):
        return f"run count {len(obs['runs'])} != {len(ref['runs'])}"
    for n, (a, b) in enumerate(zip(ref["runs"], obs["runs"])):
        for k in ("font", "rtl", "range", "glyphs", "idx"):
            if a[k] != b[k]:
                return f"run {n} {k}: observed {b[k]} expected {a[k]}"
        if abs(a["size"] - b["size"]) > 1e-9:
            return f"run {n} size"
        for k in ("pos", "adv"):
            for g, (p, q) in enumerate(zip(a[k], b[k])):
                if abs(p[0] - q[0]) > TOL or abs(p[1] - q[1]) > TOL:
                    return f"run {n} glyph {g} {k}: observed {q} expected {p}"
    if abs(ref["width"] - obs["width"]) > TOL:
        return f"width {obs['width']} != {ref['width']}"
    return None

def main():
    ref = {c["case"]: c for c in json.load(open(sys.argv[1]))}
    obs = {c["case"]: c for c in json.load(open(sys.argv[2]))}
    bad = 0
    for cid, r in ref.items():
        err = "missing" if cid not in obs else check(r, obs[cid])
        glyphs = sum(len(x["glyphs"]) for x in r["runs"])
        print(f"{'FAIL' if err else 'PASS'} {cid} ({glyphs} glyphs){': ' + err if err else ''}")
        bad += bool(err)
    print(f"{len(ref) - bad}/{len(ref)} cases match")
    sys.exit(1 if bad else 0)

main()
