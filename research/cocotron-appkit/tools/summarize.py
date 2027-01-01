#!/usr/bin/env python3
"""N01-2: per-subsystem compile and defined-class counts against E04 demand.

Usage: summarize.py BUILD.tsv MATRIX.tsv OUT.json

Pure function of its inputs (the per-file build table written by measure.py,
E04's matrix.tsv and subsystems.json), so the checker can rerun it and
reject any number it does not reproduce.
"""
import hashlib, json, os, re, sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(HERE, "tools"))
from measure import classify_class, shim_hooks  # noqa: E402

APPKIT = "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit"
CLASS_PREFIX = "_OBJC_CLASS_$_"


def read_build(path):
    rows, header = [], None
    with open(path) as f:
        for line in f:
            if line.startswith("#"):
                continue
            cols = line.rstrip("\n").split("\t")
            if header is None:
                header = cols
                continue
            r = dict(zip(header, cols))
            r["classes"] = [] if r["classes"] == "-" else r["classes"].split(",")
            r["shim_hooks_undefined"] = [] if r["shim_hooks_undefined"] == "-" else r["shim_hooks_undefined"].split(",")
            rows.append(r)
    return rows


def read_demand(path):
    """E04 AppKit class demand: {class: apps}."""
    out = {}
    with open(path) as f:
        next(f)
        for line in f:
            apps, _owner, kind, lib, sym = line.rstrip("\n").split("\t")[:5]
            if kind == "objc_class" and lib == APPKIT and sym.startswith(CLASS_PREFIX):
                out[sym[len(CLASS_PREFIX):]] = int(apps)
    return out


def summarize(build, demand, rules, hooks):
    subs = rules["order"] + ["other"]
    defined = {}
    for r in build:
        if r["status"] == "ok":
            for c in r["classes"]:
                defined.setdefault(c, r["file"])
    per = {}
    for s in subs:
        files = [r for r in build if r["subsystem"] == s]
        cls = sorted(c for c in defined if classify_class(c, rules) == s)
        dem = {c: n for c, n in demand.items() if classify_class(c, rules) == s}
        hit = sorted(c for c in dem if c in defined)
        per[s] = {
            "files": len(files),
            "files_ok": sum(r["status"] == "ok" for r in files),
            "files_failed": sorted(r["file"] for r in files if r["status"] != "ok"),
            "classes_defined": len(cls),
            "demanded_classes": len(dem),
            "demanded_classes_defined": len(hit),
            "demanded_app_cells": sum(dem.values()),
            "demanded_app_cells_defined": sum(dem[c] for c in hit),
            "demanded_missing": sorted(set(dem) - set(hit), key=lambda c: (-dem[c], c)),
        }
    tot = {k: sum(per[s][k] for s in subs) for k in
           ("files", "files_ok", "classes_defined", "demanded_classes", "demanded_classes_defined",
            "demanded_app_cells", "demanded_app_cells_defined")}
    users = {}
    for r in build:
        for h in r["shim_hooks_undefined"]:
            users.setdefault(h, []).append(r["file"])
    return {
        "v": 0,
        "subsystems": per,
        "total": tot,
        "shim": {"hooks": hooks, "undefined_in": {h: sorted(users.get(h, [])) for h in hooks}},
    }


def main():
    build_p, matrix_p, out_p = sys.argv[1:4]
    with open(os.path.join(HERE, "subsystems.json")) as f:
        rules = json.load(f)
    with open(matrix_p, "rb") as f:
        msha = hashlib.sha256(f.read()).hexdigest()
    s = summarize(read_build(build_p), read_demand(matrix_p), rules,
                  shim_hooks(os.path.join(HERE, "shim", "tirol_appkit_shim.h")))
    s["inputs"] = {"e04_matrix_sha256": msha}
    with open(out_p, "w") as f:
        json.dump(s, f, indent=1, sort_keys=True)
        f.write("\n")


if __name__ == "__main__":
    main()
