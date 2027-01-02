#!/usr/bin/env python3
"""Objective-C runtime link surface from objc4 interface facts.

Usage: surface.py <objc4 checkout> <darling checkout> <out objc-surface.tsv>

Reads only declarations, never runtime source:
  public  every header the objc4 Xcode project installs with ATTRIBUTES Public
  abi     objc-abi.h (the compiler ABI header), the runtime support functions
          in Clang's ARC specification, and every objc symbol clang 19 itself
          emits for the original probes tools/probe.m and tools/probe_arc.m
  spi     objc-internal.h and NSObject-internal.h (project Private headers)
Declarations are read from clang's JSON AST for arm64-apple-macosx11, so
__OBJC2__/arch conditionals apply and unavailable declarations are dropped.
Output: symbol, kind (func|data|class), tier, basis, header; sorted by symbol.
A symbol keeps its strongest tier (public < abi < spi).
"""
import json, os, re, subprocess, sys, tempfile

CC = os.environ.get("CC", "clang")
NM = os.environ.get("NM", "llvm-nm")
TARGET = "arm64-apple-macosx11"
# https://clang.llvm.org/docs/AutomaticReferenceCounting.html#runtime-support
ARC_DOC = """objc_autoreleasePoolPop objc_autoreleasePoolPush objc_autorelease
objc_autoreleaseReturnValue objc_copyWeak objc_destroyWeak objc_initWeak
objc_loadWeak objc_loadWeakRetained objc_moveWeak objc_release objc_retain
objc_retainAutorelease objc_retainAutoreleaseReturnValue
objc_retainAutoreleasedReturnValue objc_retainBlock objc_storeStrong
objc_storeWeak""".split()
SPI_HEADERS = ["objc-internal.h", "NSObject-internal.h"]
ABI_HEADERS = ["objc-abi.h"]
RANK = {"public": 0, "abi": 1, "spi": 2}


def public_headers(objc4):
    pbx = open(os.path.join(objc4, "objc.xcodeproj", "project.pbxproj")).read()
    hs = re.findall(r"/\* ([\w.+-]+\.h) in Headers \*/ = \{isa = PBXBuildFile;[^}]*ATTRIBUTES = \(\s*Public", pbx)
    return sorted(set(hs))


def cflags(objc4, darling, inc):
    res = subprocess.check_output([CC, "-print-resource-dir"], text=True).strip()
    sdk = os.path.join(darling, "Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk")
    return ["-target", TARGET, "-nostdinc", "-isystem", res + "/include", "-isystem", sdk + "/usr/include",
            "-isystem", darling + "/src/include", "-isystem", darling + "/framework-include",
            "-isystem", darling + "/framework-private-include", "-I", inc, "-Wno-everything"]


def walk_decls(ast):
    """Return (decl, file) for top-level decls. clang's JSON prints a file
    name only when it differs from the previously printed location (in
    document order, spellingLoc before expansionLoc), so track the last one.
    The decl's file is that of its (expansion) location."""
    last = [None]

    def scan(o):
        if isinstance(o, dict):
            if "file" in o:
                last[0] = o["file"]
            for k, v in o.items():
                if k not in ("inner", "includedFrom"):  # includedFrom names the includer
                    scan(v)
        elif isinstance(o, list):
            for x in o:
                scan(x)

    def visit(node, out):
        scan(node.get("loc", {}))
        f = last[0]
        scan(node.get("range", {}))
        for k, v in node.items():
            if k not in ("loc", "range", "inner"):
                scan(v)
        if out is not None:
            out.append((node, f))
        for c in node.get("inner", []):
            visit(c, None)

    res = []
    for d in ast.get("inner", []):
        visit(d, res)
    return res


def unavailable(node):
    for a in node.get("inner", []):
        if a.get("kind") == "UnavailableAttr":
            return True
        if a.get("kind") == "AvailabilityAttr" and a.get("unavailable") and a.get("platform") in ("macos", "macosx"):
            return True
    return False


def declared(objc4, darling, headers):
    with tempfile.TemporaryDirectory() as tmp:
        inc = os.path.join(tmp, "inc")
        os.makedirs(inc)
        os.symlink(os.path.join(objc4, "runtime"), os.path.join(inc, "objc"))
        tu = os.path.join(tmp, "tu.m")
        with open(tu, "w") as f:
            for h in headers:
                f.write("#include <objc/%s>\n" % h)
        out = subprocess.run([CC] + cflags(objc4, darling, inc) + ["-fsyntax-only", "-Xclang", "-ast-dump=json", tu],
                             check=True, capture_output=True, text=True).stdout
    ast = json.loads(out)
    got = {}
    for node, f in walk_decls(ast):
        h = os.path.basename(f or "")
        if h not in headers or os.path.dirname(f) != os.path.join(inc, "objc"):
            continue
        k, name = node.get("kind"), node.get("name")
        if not name or node.get("isImplicit") or unavailable(node):
            continue
        sym = node.get("mangledName") or "_" + name
        if k == "FunctionDecl" and node.get("storageClass") != "static" and not node.get("inline"):
            got.setdefault(sym, ("func", h))
        elif k == "VarDecl" and node.get("storageClass") == "extern":
            got.setdefault(sym, ("data", h))
        elif k == "ObjCInterfaceDecl" and any(a.get("kind") == "ObjCRootClassAttr" for a in node.get("inner", [])):
            # a root class is the runtime's own definition; @class forward
            # declarations of Foundation classes are not
            for pre in ("_OBJC_CLASS_$_", "_OBJC_METACLASS_$_"):
                got.setdefault(pre + name, ("class", h))
    return got


def probe(objc4, darling, here):
    seen = {}
    with tempfile.TemporaryDirectory() as tmp:
        inc = os.path.join(tmp, "inc")
        os.makedirs(inc)
        os.symlink(os.path.join(objc4, "runtime"), os.path.join(inc, "objc"))
        for src, extra in (("probe.m", ["-fobjc-exceptions"]), ("probe_arc.m", ["-fobjc-arc", "-fobjc-exceptions"])):
            obj = os.path.join(tmp, src + ".o")
            subprocess.run([CC] + cflags(objc4, darling, inc) + extra + ["-O0", "-c", os.path.join(here, src), "-o", obj], check=True)
            nm = subprocess.run([NM, "-u", "-j", obj], check=True, capture_output=True, text=True).stdout.split()
            for s in nm:
                if re.search(r"objc|OBJC", s):
                    seen.setdefault(s, src)
    return seen


def main():
    objc4, darling, out = sys.argv[1:4]
    here = os.path.dirname(os.path.abspath(__file__))
    pub = public_headers(objc4)
    if not {"runtime.h", "message.h", "objc.h", "NSObject.h"} <= set(pub):
        sys.exit("surface.py: unexpected public header set %s" % pub)
    rows = {}

    def put(sym, kind, tier, basis, header):
        old = rows.get(sym)
        if old is None or RANK[tier] < RANK[old[1]]:
            rows[sym] = (kind, tier, basis, header)

    for sym, (kind, h) in declared(objc4, darling, pub).items():
        put(sym, kind, "public", "objc4-public-header", h)
    for sym, (kind, h) in declared(objc4, darling, ABI_HEADERS).items():
        put(sym, kind, "abi", "objc4-abi-header", h)
    spi = declared(objc4, darling, SPI_HEADERS)
    for name in ARC_DOC:
        sym = "_" + name
        if sym not in spi and sym not in rows:
            sys.exit("surface.py: ARC runtime function %s not declared in objc4" % name)
        put(sym, "func", "abi", "clang-arc-spec", rows.get(sym, (0, 0, 0, spi.get(sym, ("", "-"))[1]))[3])
    for sym, src in probe(objc4, darling, here).items():
        kind = "class" if sym.startswith(("_OBJC_CLASS_$_", "_OBJC_METACLASS_$_")) else "data" if sym.startswith(("_OBJC_EHTYPE", "__objc_empty")) else "func"
        if sym.startswith(("_OBJC_CLASS_$_TProbe", "_OBJC_METACLASS_$_TProbe", "_OBJC_CLASS_$_TArc", "_OBJC_METACLASS_$_TArc")):
            continue
        put(sym, kind, "abi", "clang-codegen:" + src, rows.get(sym, spi.get(sym, ("", "-")))[-1])
    for sym, (kind, h) in spi.items():
        put(sym, kind, "spi", "objc4-private-header", h)
    with open(out, "w") as o:
        o.write("symbol\tkind\ttier\tbasis\theader\n")
        for sym in sorted(rows):
            o.write("%s\t%s\t%s\t%s\t%s\n" % ((sym,) + rows[sym]))
    tiers = {}
    for r in rows.values():
        tiers[r[1]] = tiers.get(r[1], 0) + 1
    print("public headers:", " ".join(pub))
    print("surface:", len(rows), tiers)


if __name__ == "__main__":
    main()
