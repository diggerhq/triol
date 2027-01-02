#!/usr/bin/env python3
"""Source-level scan of one candidate: which E04-demanded Foundation/AppKit
classes and C names its public headers declare and its sources implement.

usage: scan.py <candidates.json> <src-dir> <v2-demand-dir> <out.json>
Only names and counts are written, never source text."""
import json, os, re, sys

FW_LIB = {
    "Foundation": "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation",
    "AppKit": "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit",
}
CLASS_PREFIXES = ("_OBJC_CLASS_$_", "_OBJC_METACLASS_$_")
HDR = (".h",)
SRC = (".m", ".mm", ".c", ".cc", ".cpp")
COMMENT = re.compile(r"/\*.*?\*/|//[^\n]*", re.S)
IFACE = re.compile(r"@interface\s+([A-Za-z_]\w*)(?!\w|\s*\()")
IMPL = re.compile(r"@implementation\s+([A-Za-z_]\w*)(?!\w|\s*\()")
IDENT = re.compile(r"[A-Za-z_]\w*")


def class_name(sym):
    for p in CLASS_PREFIXES:
        if sym.startswith(p):
            return sym[len(p):]
    raise ValueError("not a class symbol: " + sym)


def parts(cand):
    """The candidate tree plus the stack it needs to provide the framework."""
    yield cand
    for s in cand.get("stack", []):
        yield s


def demand(v2dir, framework):
    """{kind: {name: apps}} for one framework from E04 matrix.tsv."""
    lib = FW_LIB[framework]
    out = {"objc_class": {}, "c": {}}
    with open(os.path.join(v2dir, "matrix.tsv")) as f:
        head = f.readline().rstrip("\n").split("\t")
        ix = {k: i for i, k in enumerate(head)}
        for line in f:
            r = line.rstrip("\n").split("\t")
            if r[ix["lib"]] != lib or r[ix["kind"]] not in out:
                continue
            kind, sym, apps = r[ix["kind"]], r[ix["symbol"]], int(r[ix["apps"]])
            name = class_name(sym) if kind == "objc_class" else sym[1:]
            ids = set(r[ix["app_ids"]].split(","))
            if len(ids) != apps:
                raise ValueError("inconsistent E04 count for " + sym)
            out[kind].setdefault(name, set()).update(ids)
    return {k: {n: len(ids) for n, ids in rows.items()} for k, rows in out.items()}


def walk(root, subdirs, exts):
    for sd in subdirs:
        base = os.path.normpath(os.path.join(root, sd))
        for dp, dn, fn in os.walk(base):
            dn[:] = sorted(d for d in dn if d not in (".git", "submodules", "Tools", "tools", "services", "Tests", "tests", "test", "Examples", "examples"))
            for n in sorted(fn):
                if n.endswith(exts) and os.path.isfile(os.path.join(dp, n)):
                    yield os.path.join(dp, n)


def read(p):
    with open(p, "rb") as f:
        return COMMENT.sub(" ", f.read().decode("utf-8", "replace"))


def scan(cand, srcdir, v2dir):
    dem = demand(v2dir, cand["framework"])
    cnames = set(dem["c"])
    declared_cls, impl_cls, declared_c = set(), set(), set()
    nh = ns = 0
    for part in parts(cand):
        root = os.path.join(srcdir, part["repo"], part.get("root", "."))
        for p in walk(root, part["headers"], HDR):
            nh += 1
            t = read(p)
            declared_cls.update(IFACE.findall(t))
            declared_c.update(cnames.intersection(IDENT.findall(t)))
        for p in walk(root, part["sources"], SRC):
            ns += 1
            impl_cls.update(IMPL.findall(read(p)))
    return {
        "v": 0, "id": cand["id"], "framework": cand["framework"],
        "headers_scanned": nh, "sources_scanned": ns,
        "classes_implemented_total": len(impl_cls),
        "demand": {k: len(v) for k, v in dem.items()},
        "declared_classes": sorted(declared_cls & set(dem["objc_class"])),
        "implemented_classes": sorted(impl_cls & set(dem["objc_class"])),
        "declared_c": sorted(declared_c),
    }


def main():
    cj, srcdir, v2dir, out = sys.argv[1:5]
    cands = json.load(open(cj))["candidates"]
    res = [scan(c, srcdir, v2dir) for c in cands]
    with open(out, "w") as f:
        json.dump({"v": 0, "scan": res}, f, indent=1, sort_keys=True)
        f.write("\n")
    for r in res:
        print(r["id"], r["framework"], "cls decl/impl/demand", len(r["declared_classes"]), len(r["implemented_classes"]), r["demand"]["objc_class"],
              "c decl/demand", len(r["declared_c"]), r["demand"]["c"])


if __name__ == "__main__":
    main()
