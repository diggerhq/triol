#!/usr/bin/env python3
"""N01-2-3: recount N01-2's per-subsystem numbers with the font TUs compiled.

Usage: recount.py FONTS.tsv MATRIX.tsv OUTDIR

Takes N01-2's table (base/build-files.tsv), replaces the rows of the TUs in
FONTS.tsv with their new status and classes, and writes OUTDIR/build-files.tsv
(N01-2's columns) and OUTDIR/summary.json: N01-2's summary shape recomputed,
plus "delta" against base/summary.json and the E04-demanded classes gained.

The counting mirrors N01-2's tools/summarize.py (same rules, base/subsystems.json);
check.py full requires N01-2's own summarize.py to give the same summary on
the merged table. A pure function of its inputs.
"""
import hashlib, json, os, re, sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BASE = os.path.join(HERE, "base")
APPKIT = "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit"
PREFIX = "_OBJC_CLASS_$_"
N012_COLS = ["file", "subsystem", "status", "first_error", "classes", "shim_hooks_undefined"]
SUMS = ("files", "files_ok", "classes_defined", "demanded_classes", "demanded_classes_defined",
        "demanded_app_cells", "demanded_app_cells_defined")


def read_tsv(path):
    head, rows, header = [], [], None
    with open(path) as f:
        for line in f:
            if line.startswith("#"):
                head.append(line)
                continue
            cols = line.rstrip("\n").split("\t")
            if header is None:
                header = cols
            else:
                rows.append(dict(zip(header, cols)))
    return head, rows


def merge(base_rows, font_rows):
    new = {r["file"]: r for r in font_rows}
    missing = set(new) - {r["file"] for r in base_rows}
    if missing:
        raise ValueError("fonts rows not in N01-2's table: %s" % sorted(missing))
    return [{k: new.get(r["file"], r)[k] for k in N012_COLS} for r in base_rows]


def classify(name, rules):
    for s in rules["order"]:
        if re.fullmatch(rules["class_rules"][s], name):
            return s
    return "other"


def demand(matrix):
    out = {}
    with open(matrix) as f:
        next(f)
        for line in f:
            apps, _o, kind, lib, sym = line.rstrip("\n").split("\t")[:5]
            if kind == "objc_class" and lib == APPKIT and sym.startswith(PREFIX):
                out[sym[len(PREFIX):]] = int(apps)
    return out


def summarize(rows, dem, rules, hooks):
    subs = rules["order"] + ["other"]
    defined = {}
    for r in rows:
        if r["status"] == "ok" and r["classes"] != "-":
            for c in r["classes"].split(","):
                defined.setdefault(c, r["file"])
    per = {}
    for s in subs:
        files = [r for r in rows if r["subsystem"] == s]
        d = {c: n for c, n in dem.items() if classify(c, rules) == s}
        hit = sorted(c for c in d if c in defined)
        per[s] = {
            "files": len(files),
            "files_ok": sum(r["status"] == "ok" for r in files),
            "files_failed": sorted(r["file"] for r in files if r["status"] != "ok"),
            "classes_defined": sum(classify(c, rules) == s for c in defined),
            "demanded_classes": len(d),
            "demanded_classes_defined": len(hit),
            "demanded_app_cells": sum(d.values()),
            "demanded_app_cells_defined": sum(d[c] for c in hit),
            "demanded_missing": sorted(set(d) - set(hit), key=lambda c: (-d[c], c)),
        }
    users = {}
    for r in rows:
        if r["shim_hooks_undefined"] != "-":
            for h in r["shim_hooks_undefined"].split(","):
                users.setdefault(h, []).append(r["file"])
    return {"v": 0, "subsystems": per, "total": {k: sum(per[s][k] for s in subs) for k in SUMS},
            "shim": {"hooks": hooks, "undefined_in": {h: sorted(users.get(h, [])) for h in hooks}}}


def delta(base, new, dem):
    out = {"total": {k: new["total"][k] - base["total"][k] for k in SUMS}, "subsystems": {}}
    for s, n in new["subsystems"].items():
        b = base["subsystems"][s]
        d = {k: n[k] - b[k] for k in SUMS if n[k] != b[k]}
        gained = sorted(set(b["demanded_missing"]) - set(n["demanded_missing"]), key=lambda c: (-dem[c], c))
        if gained:
            d["demanded_gained"] = [{"class": c, "apps": dem[c]} for c in gained]
        fixed = sorted(set(b["files_failed"]) - set(n["files_failed"]))
        if fixed:
            d["files_fixed"] = fixed
        if d:
            out["subsystems"][s] = d
    return out


def recount(fonts_tsv, matrix):
    _h, base_rows = read_tsv(os.path.join(BASE, "build-files.tsv"))
    _h, font_rows = read_tsv(fonts_tsv)
    rows = merge(base_rows, font_rows)
    with open(os.path.join(BASE, "subsystems.json")) as f:
        rules = json.load(f)
    with open(os.path.join(BASE, "summary.json")) as f:
        base = json.load(f)
    dem = demand(matrix)
    s = summarize(rows, dem, rules, base["shim"]["hooks"])
    with open(matrix, "rb") as f:
        s["inputs"] = {"e04_matrix_sha256": hashlib.sha256(f.read()).hexdigest()}
    if s["inputs"] != base["inputs"]:
        raise ValueError("E04 matrix differs from N01-2's: %s" % s["inputs"])
    s["delta_vs_n01_2"] = delta(base, s, dem)
    return rows, s


def write(rows, summary, outdir):
    head, _r = read_tsv(os.path.join(BASE, "build-files.tsv"))
    with open(os.path.join(outdir, "build-files.tsv"), "w") as f:
        f.writelines(head)
        f.write("\t".join(N012_COLS) + "\n")
        for r in rows:
            f.write("\t".join(r[k] for k in N012_COLS) + "\n")
    with open(os.path.join(outdir, "summary.json"), "w") as f:
        json.dump(summary, f, indent=1, sort_keys=True)
        f.write("\n")


def main():
    rows, s = recount(sys.argv[1], sys.argv[2])
    write(rows, s, sys.argv[3])
    print(json.dumps(s["delta_vs_n01_2"], indent=1))


if __name__ == "__main__":
    main()
