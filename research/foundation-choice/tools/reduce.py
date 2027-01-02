#!/usr/bin/env python3
"""Reduce compile.py's raw output to results/build-files.tsv: one row per
compiled file with status, first error and the E04-demanded Foundation/AppKit
symbols its object defines. usage: reduce.py <build.json> <v2-demand-dir> <out.tsv>"""
import json, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import scan


def demanded_symbols(v2dir):
    names = set()
    for fw in scan.FW_LIB:
        d = scan.demand(v2dir, fw)
        names.update("_OBJC_CLASS_$_" + k for k in d["objc_class"])
        names.update("_" + k for k in d["c"])
    return names


def main():
    raw, v2dir, out = sys.argv[1:4]
    b = json.load(open(raw))
    want = demanded_symbols(v2dir)
    rows = []
    for cand in sorted(b["files"]):
        for r in sorted(b["files"][cand], key=lambda r: r["file"]):
            syms = ",".join(s for s in r["syms"] if s in want)
            err = r["error"].replace("\t", " ").replace("\n", " ")
            rows.append("\t".join([cand, r["file"], "ok" if r["ok"] else "fail", err, syms or "-"]))
    with open(out, "w") as f:
        f.write("# clang: %s; target: %s\n" % (b["clang"], b["target"]))
        f.write("candidate\tfile\tstatus\tfirst_error\tdemanded_symbols\n")
        f.write("\n".join(rows) + "\n")


if __name__ == "__main__":
    main()
