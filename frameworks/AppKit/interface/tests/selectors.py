#!/usr/bin/env python3
"""List the selectors the interface headers declare, or join them with demand.

  selectors.py list <header>...            -> "<Class> <+|-><selector>" lines
  selectors.py demand <selectors.tsv> <header>...
                                            -> TSV: class, kind, selector, apps
Apps is the E04 count of corpus apps that reference the selector (any class),
or 0 when E04 has no row. Parsing is for these headers only: one declaration
per method, parameters "label:(type)name".
"""
import re
import sys


def declared(paths):
    out = []
    for path in paths:
        text = re.sub(r"//[^\n]*", "", open(path).read())
        for cls, body in re.findall(r"@interface\s+(\w+)[^{\n]*(?:\{.*?\})?(.*?)@end", text, re.S):
            for stmt in body.split(";"):
                m = re.match(r"\s*([-+])\s*\([^)]*\)\s*(.*)$", stmt, re.S)
                if not m:
                    continue
                rest = " ".join(m.group(2).split())
                labels = re.findall(r"(\w+)\s*:", rest)
                sel = "".join(l + ":" for l in labels) if labels else rest
                out.append((cls, m.group(1), sel))
    return out


def main(argv):
    if argv[0] == "list":
        for cls, kind, sel in declared(argv[1:]):
            print(f"{cls} {kind}{sel}")
        return 0
    if argv[0] == "demand":
        apps = {}
        with open(argv[1]) as f:
            next(f)
            for line in f:
                rank, n, sel = line.rstrip("\n").split("\t")
                apps[sel] = int(n)
        print("class\tkind\tselector\tapps")
        for cls, kind, sel in declared(argv[2:]):
            print(f"{cls}\t{kind}\t{sel}\t{apps.get(sel, 0)}")
        return 0
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
