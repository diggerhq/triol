"""Runs the E03 vectors (vectors/cases.json) and writes or checks evidence.

    python3 -m qa.visual.selftest                # check; exit 1 on any mismatch
    python3 -m qa.visual.selftest --write        # regenerate evidence/
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys

from . import axdiff, compare, demo, png, raster

HERE = os.path.dirname(os.path.abspath(__file__))
EVID = os.path.join(HERE, "evidence")

def _load(path):
    with open(path) as f:
        return json.load(f)



def _state(d):
    d = dict(d)
    if "omit" in d:
        d["omit"] = set(d["omit"])
    return d


def shift_rows(img, dy):
    o, s = img.copy(), img.w * 4
    for y in range(img.h):
        sy = min(max(y - dy, 0), img.h - 1)
        o.px[y * s:(y + 1) * s] = img.px[sy * s:(sy + 1) * s]
    return o


def delete_row(img, r):
    o, s = img.copy(), img.w * 4
    for y in range(r, img.h - 1):
        o.px[y * s:(y + 1) * s] = img.px[(y + 1) * s:(y + 2) * s]
    return o


def run_case(case, group):
    ref = demo.build(_state(case.get("ref", {})))
    st = dict(case.get("ref", {}))
    st.update(case.get("state", {}))
    act = demo.build(_state(st))
    exp_img = raster.render(ref["scene"], "grid4")
    act_img = raster.render(act["scene"], case["aa"])
    e = case.get("edit", {})
    if "shift_rows" in e:
        act_img = shift_rows(act_img, e["shift_rows"])
    if "delete_row" in e:
        act_img = delete_row(act_img, e["delete_row"])
    spec = json.loads(json.dumps(ref["regions"]))
    if "defaults" in case:
        spec["defaults"] = case["defaults"]
    for r in spec["regions"]:
        if r["name"] in case.get("ignore", []):
            r["kind"] = "ignore"
    v = compare.compare(exp_img, act_img, spec)
    d = axdiff.diff(ref["ax"], act["ax"])
    errs = []
    if group == "positive":
        if v["status"] != "pass":
            errs.append(compare.summary(v))
        if d:
            errs.append(f"ax: {d}")
    elif group == "negative":
        failed = set(v["failed"])
        for r in case["fail"]:
            if r not in failed:
                errs.append(f"region {r} did not fail")
        if "*" not in case["may_fail"]:
            extra = failed - set(case["fail"]) - set(case["may_fail"])
            if extra:
                errs.append(f"unexpected failing regions {sorted(extra)}")
        for r, off in case.get("shifted_by", {}).items():
            got = next(s.get("hint", {}).get("shifted_by") for s in v["regions"] if s["name"] == r)
            if got != off:
                errs.append(f"{r}: shift hint {got} != {off}")
        missing = {x["path"] for x in d if x["kind"] == "missing"}
        for p in case.get("ax_missing", []):
            if p not in missing:
                errs.append(f"ax did not report missing {p}")
    else:
        if v["status"] != case["expect"]:
            errs.append(f"expected {case['expect']}, got {compare.summary(v)}")
    return {"id": case["id"], "group": group, "status": v["status"], "failed": v["failed"],
            "summary": compare.summary(v), "ax_missing": sorted(x["path"] for x in d if x["kind"] == "missing"),
            "ok": not errs, "errors": errs}, exp_img, act_img


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(prog="python3 -m qa.visual.selftest")
    ap.add_argument("--write", action="store_true")
    a = ap.parse_args(argv)
    cases = _load(os.path.join(HERE, "vectors", "cases.json"))
    results, bad = [], 0
    pngs = {}
    for group in ("positive", "negative", "tolerance_controls"):
        for c in cases[group]:
            r, ei, ai = run_case(c, group)
            results.append(r)
            pngs[c["id"]] = hashlib.sha256(png.encode(ai)).hexdigest()
            print(f"{'ok  ' if r['ok'] else 'BAD '} {group:18} {c['id']:28} {r['summary'][:110]}")
            for e in r["errors"]:
                print(f"       {e}")
            bad += not r["ok"]
            if a.write and c["id"] in ("aa-grid4-vs-rooks8", "row-shift-ok-button", "glyph-swap-ok-O-Q", "missing-ok"):
                png.write(os.path.join(EVID, f"{c['id']}.actual.png"), ai)
                compare.compare(ei, ai, demo.build({})["regions"], os.path.join(EVID, f"{c['id']}.diff.png"))
    ref_png = png.encode(raster.render(demo.build({})["scene"], "grid4"))
    record = {"v": 0, "reference_png_sha256": hashlib.sha256(ref_png).hexdigest(),
              "actual_png_sha256": pngs, "results": results}
    path = os.path.join(EVID, "selftest.json")
    if a.write:
        with open(os.path.join(EVID, "reference.png"), "wb") as f:
            f.write(ref_png)
        with open(path, "w") as f:
            json.dump(record, f, indent=1, sort_keys=True)
            f.write("\n")
    else:
        committed = _load(path)
        if committed != record:
            print("BAD  evidence/selftest.json differs from this run (rasterizer or comparator changed; "
                  "rerun with --write and review the diff)")
            bad += 1
    print(f"PASS {len(results)} vectors" if not bad else f"FAIL {bad} problem(s)")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
