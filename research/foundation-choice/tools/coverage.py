#!/usr/bin/env python3
"""Coverage of the E04 Foundation/AppKit demand per candidate, from
results/scan.json (source scan) and results/build-files.tsv (compile run).

usage: coverage.py <candidates.json> <scan.json> <build-files.tsv> <v2-demand-dir> <out.json> [--check]
Numbers: names = distinct demanded names; cells = sum of app counts (E04
weighting). Tiers: declared (public headers), implemented (@implementation in
sources; classes only), compiled (an arm64 object that compiled defines the
symbol)."""
import json, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import scan as scanmod


def build_table(path):
    t = {}
    with open(path) as f:
        for line in f:
            if line.startswith("#") or line.startswith("candidate\t"):
                continue
            c, fn, st, err, syms = line.rstrip("\n").split("\t")
            t.setdefault(c, []).append((fn, st, err, [s for s in syms.split(",") if s and s != "-"]))
    return t


def tier(names, dem):
    names = set(names) & set(dem)
    tot_c = sum(dem.values())
    return {"names": len(names), "cells": sum(dem[n] for n in names),
            "names_pct": round(100.0 * len(names) / len(dem), 1) if dem else 0.0,
            "cells_pct": round(100.0 * sum(dem[n] for n in names) / tot_c, 1) if tot_c else 0.0}


def compute(cands, scanj, table, v2dir):
    sc = {r["id"]: r for r in scanj["scan"]}
    out = []
    for cand in cands:
        cid, fw = cand["id"], cand["framework"]
        dem = scanmod.demand(v2dir, fw)
        rows = table.get(cid, [])
        if not rows or len(rows) != sc[cid]["sources_scanned"] or len({r[0] for r in rows}) != len(rows):
            raise ValueError("missing or duplicate translation units for " + cid)
        for fn, status, error, symbols in rows:
            if status not in ("ok", "fail") or (status == "fail" and symbols):
                raise ValueError("invalid build evidence for " + fn)
        ok = [r for r in rows if r[1] == "ok"]
        syms = {s for r in ok for s in r[3]}
        comp_cls = {s[len("_OBJC_CLASS_$_"):] for s in syms if s.startswith("_OBJC_CLASS_$_")}
        comp_c = {s[1:] for s in syms if not s.startswith("_OBJC_CLASS_$_")}
        errs = {}
        for r in rows:
            if r[1] != "ok":
                errs[r[2]] = errs.get(r[2], 0) + 1
        s = sc[cid]
        out.append({
            "id": cid, "framework": fw,
            "demand": {"classes": len(dem["objc_class"]), "class_cells": sum(dem["objc_class"].values()),
                       "c": len(dem["c"]), "c_cells": sum(dem["c"].values())},
            "files": {"total": len(rows), "compiled": len(ok),
                      "compiled_pct": round(100.0 * len(ok) / len(rows), 1) if rows else 0.0},
            "classes": {"declared": tier(s["declared_classes"], dem["objc_class"]),
                        "implemented": tier(s["implemented_classes"], dem["objc_class"]),
                        "compiled": tier(comp_cls, dem["objc_class"])},
            "c": {"declared": tier(s["declared_c"], dem["c"]),
                  "compiled": tier(comp_c, dem["c"])},
            "top_errors": [[e, n] for e, n in sorted(errs.items(), key=lambda x: (-x[1], x[0]))[:5]],
            "missing_compiled_classes_top": [k for k in sorted(dem["objc_class"], key=lambda k: (-dem["objc_class"][k], k)) if k not in comp_cls][:15],
        })
    return {"v": 0, "coverage": out}


def main():
    cj, sj, bt, v2dir, outp = sys.argv[1:6]
    check = "--check" in sys.argv
    res = compute(json.load(open(cj))["candidates"], json.load(open(sj)), build_table(bt), v2dir)
    text = json.dumps(res, indent=1, sort_keys=True) + "\n"
    if check:
        if open(outp).read() != text:
            print("coverage check: FAIL (committed coverage.json does not reproduce)")
            sys.exit(1)
        print("coverage check: PASS")
        return
    open(outp, "w").write(text)


if __name__ == "__main__":
    main()
