#!/usr/bin/env python3
"""Raw symbol table of the N01 darling-foundation pool.

Usage: extract.py <N01 build.json> <N01 work dir> <out symbols.tsv> <out failures.tsv>

For every object N01's compile.py produced for candidate darling-foundation,
llvm-nm lists its external symbols. One row per (part, state, symbol):
part is the stack member (first path component of the source), state is D
(defined) or U (undefined), nfiles the number of objects of that part with
that state. A symbol both defined and undefined inside one part keeps only D.
Failed translation units go to failures.tsv with N01's first error.
"""
import collections, hashlib, json, os, subprocess, sys

CAND = "darling-foundation"
NM = os.environ.get("NM", "llvm-nm")


def part_of(rel):
    p = rel.split("/")[0]
    return "darling-coreautolayout" if rel.startswith("darling-cocotron/CoreAutoLayout/") else p


def main():
    build, work, out, fail_out = sys.argv[1:5]
    files = json.load(open(build))["files"][CAND]
    state = collections.defaultdict(lambda: collections.Counter())
    fails = []
    for f in sorted(files, key=lambda f: f["file"]):
        part = part_of(f["file"])
        if not f["ok"]:
            fails.append((part, f["file"], f["error"]))
            continue
        obj = os.path.join(work, "obj", CAND, hashlib.sha256(f["file"].encode()).hexdigest()[:16] + ".o")
        nm = subprocess.run([NM, "-g", "-P", obj], check=True, capture_output=True, text=True).stdout
        for line in nm.splitlines():
            name, typ = line.split()[:2]
            state[(part, name)]["U" if typ == "U" else "D"] += 1
    rows = []
    for (part, name), c in state.items():
        st = "D" if c["D"] else "U"
        rows.append((part, st, name, c[st]))
    rows.sort()
    with open(out, "w") as o:
        o.write("part\tstate\tsymbol\tnfiles\n")
        for r in rows:
            o.write("%s\t%s\t%s\t%d\n" % r)
    with open(fail_out, "w") as o:
        o.write("part\tfile\terror\n")
        for r in fails:
            o.write("%s\t%s\t%s\n" % (r[0], r[1], r[2].replace("\t", " ")))
    print(len(rows), "symbol rows,", len(fails), "failed files")


if __name__ == "__main__":
    main()
