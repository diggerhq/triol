#!/usr/bin/env python3
"""L03: plan and build the system library and framework tree. Original code, Apache-2.0.

  python3 -I tools/layout.py plan  [--check]          # vectors/layout.json (summary of the plan)
  python3 -I tools/layout.py build OUT [--drop LIB:SYM]... [--provider INSTALL=OBJ]...

Inputs: E04 research/v2-demand/matrix.tsv (what apps bind), vectors/versions.json
(what versions they demand, from E01 detail), facts/structure.json (umbrellas,
sub-library placement, bundle ids, trap), and L04's xnu-l04.json (kernel names).

`build` writes OUT/root/ (the tree: /usr/lib, /System/Library/Frameworks,
/System/Library/PrivateFrameworks), OUT/plan.json (every image and export) and
OUT/MANIFEST.tsv (every path with its sha256 or symlink target). Each image is a
thin arm64 MH_DYLIB linked by ld64.lld with its install name, current and
compatibility version, LC_REEXPORT_DYLIB for each sub-library, and one export per
demanded name. A name with no implementation is a trapping stub: functions trap
(facts/structure.json "trap"); data names are zero-filled storage in __DATA.
A --provider object links real code into an image; the names it defines are
exported from it and get no stub.
"""
import argparse
import hashlib
import json
import os
import plistlib
import re
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
REPO = HERE.parent.parent
MATRIX = REPO / "research" / "v2-demand" / "matrix.tsv"
L04 = REPO / "runtime" / "libsystem_kernel" / "facts" / "xnu-l04.json"
STRUCTURE = HERE / "facts" / "structure.json"
VERSIONS = HERE / "vectors" / "versions.json"
SUMMARY = HERE / "vectors" / "layout.json"
TARGET = "arm64-apple-macos14"
FW = re.compile(r"^(?P<root>.*/(?P<name>[^/]+)\.framework)/Versions/(?P<ver>[^/]+)/(?P<exe>[^/]+)$")

# Swift mangling suffixes that name data (descriptors, metadata, witness tables,
# property descriptors) rather than code. Everything else Swift is a function.
SWIFT_DATA = re.compile(r"(Mn|Mp|Mf|Mc|MV|Mm|MXE|Tq|TL|WP|Wp|Ws|Wb|WL|vp|N|Nr|Oh|MK|Mz|Mj|Mu|ML|Tx|Tu|TV)$")
# C names that are data: ObjC class/metaclass/ivar and EH type symbols, well-known
# globals, and the k-prefixed / NS...Key constants frameworks export.
C_DATA = re.compile(
    r"^(_OBJC_(CLASS|METACLASS|IVAR|EHTYPE)_\$_|__NSConcrete[A-Za-z]*Block$|___stack_chk_guard$|___std(in|out|err)p$|"
    r"__DefaultRuneLocale$|_environ$|_mach_task_self_$|_vm_page_(size|mask|shift)$|_vm_kernel_page_(size|mask|shift)$|"
    r"__objc_empty_(cache|vtable)$|___CFConstantStringClassReference$|__dispatch_(main_q|source_type_[a-z_]+|data_destructor_[a-z]+|queue_attr_concurrent)$|"
    r"__os_log_default$|__os_activity_(current|none)$|_NSConcrete|___CFTollFree|__c_locale$|_optarg$|_optind$|_opterr$|_optopt$|_errno$|_daylight$|_timezone$|_tzname$|_sys_(errlist|nerr|siglist|signame)$|"
    r"_k[A-Z][A-Za-z0-9_]*$|_NS[A-Za-z0-9]*(Key|Notification|Name|Attribute|Exception|Domain|Identifier|Option|Type|Mode|Constant|Value|Dictionary)s?$|"
    r"__ZT[VIS]|_NSApp$|_kCFAllocator)")


def stub_kind(kind, sym):
    if kind in ("objc_class", "objc_ivar"):
        return "data"
    if sym.startswith("_$s") or sym.startswith("$s") or sym.startswith("_$S"):
        return "data" if SWIFT_DATA.search(sym) else "code"
    return "data" if C_DATA.search(sym) else "code"


def data_size(sym):
    if sym.startswith(("_OBJC_CLASS_$_", "_OBJC_METACLASS_$_")):
        return 40
    if sym.startswith("_OBJC_IVAR_$_"):
        return 8
    return 64


def read_matrix(path=MATRIX):
    rows = []
    with open(path, newline="") as f:
        head = f.readline().rstrip("\n").split("\t")
        for line in f:
            r = dict(zip(head, line.rstrip("\n").split("\t")))
            rows.append({"apps": r["app_ids"].split(","), "kind": r["kind"], "lib": r["lib"], "symbol": r["symbol"]})
    return rows


def l04_names():
    d = json.loads(L04.read_text())
    names = set()
    for e in d["bsd"]:
        names.add("_" + e["name"])
        names.add("_" + e["name"] + "$NOCANCEL")
        names.add("___" + e["name"])
    for e in d["user_traps"] + d["mach"]:
        names.add("_" + e["name"])
    for sub in d["mig"].values():
        for r in sub.get("routines", []):
            names.add("_" + r["name"])
    names.discard("_nosys")
    return names


def vparse(s):
    a, b, c = (int(x) for x in s.split("."))
    return (a << 16) | (b << 8) | c


def place(structure, lib, sym, kernel):
    """Return the chain of install names from the umbrella down to the image that holds sym."""
    chain = [lib]
    while lib in structure["umbrellas"]:
        u = structure["umbrellas"][lib]
        dest = u["default"]
        for s in u["subs"]:
            if re.search(s["match"], sym) or (s.get("l04_names") and sym in kernel):
                dest = s["path"]
                break
        if dest == lib:
            break
        lib = dest
        chain.append(lib)
    return chain


def bundle(install):
    m = FW.match(install)
    if not m or m.group("exe") != m.group("name"):
        return None
    return {"root": m.group("root"), "name": m.group("name"), "version": m.group("ver")}


def plan(matrix=None, drop=()):
    structure = json.loads(STRUCTURE.read_text())
    versions = json.loads(VERSIONS.read_text())["libraries"]
    kernel = l04_names()
    images = {}

    def image(path):
        if path not in images:
            images[path] = {"install_name": path, "exports": {}, "reexports": [], "demand_apps": set()}
        return images[path]

    for lib in versions:
        image(lib)
    for umb, u in structure["umbrellas"].items():
        image(umb)
        for s in u["subs"]:
            image(s["path"])
        image(u["default"])
    for umb, u in structure["umbrellas"].items():
        subs = [s["path"] for s in u["subs"]] + [u["default"]]
        for s in subs:
            if s != umb and s not in images[umb]["reexports"]:
                images[umb]["reexports"].append(s)
    skipped = {}
    drop = set(drop)
    for r in (matrix if matrix is not None else read_matrix()):
        if r["lib"].startswith("@"):
            skipped[r["lib"]] = skipped.get(r["lib"], 0) + 1
            continue
        chain = place(structure, r["lib"], r["symbol"], kernel)
        image(r["lib"])["demand_apps"].update(r["apps"])
        if (r["lib"], r["symbol"]) in drop:
            continue
        holder = image(chain[-1])
        holder["exports"].setdefault(r["symbol"], stub_kind(r["kind"], r["symbol"]))
    # Drop sub-libraries nothing lands in: no demand, no exports, no re-exports of their own.
    for umb in list(structure["umbrellas"]):
        keep = []
        for s in images[umb]["reexports"]:
            sm = images[s]
            if sm["exports"] or s in versions or (s in structure["umbrellas"] and any(images[x]["exports"] for x in sm["reexports"])):
                keep.append(s)
            else:
                del images[s]
        images[umb]["reexports"] = keep
    out = []
    parent = {s: umb for umb, im in images.items() for s in im["reexports"]}
    for path in sorted(images):
        im = images[path]
        top = path
        while top in parent:
            top = parent[top]
        v = versions.get(path)
        if v:
            compat, current, basis = v["compat_min"], v["current_max"], "E01 LC_LOAD_DYLIB (compat = highest demanded, current = highest linked)"
            if compat == "0.0.0":
                compat, basis = "1.0.0", basis + "; demanded 0.0.0 (any), provides 1.0.0"
        else:
            tv = versions.get(top, {"current_max": "1.0.0"})
            compat, current, basis = "1.0.0", tv["current_max"], "inferred: sub-library not loaded directly; current follows umbrella " + top
        b = bundle(path)
        if b:
            bid = structure["bundle_ids"].get(b["name"], "com.apple." + b["name"])
            b["identifier"] = bid
        out.append({"install_name": path, "compat": compat, "current": current, "version_basis": basis,
                    "reexports": im["reexports"], "bundle": b, "umbrella": top if top != path else None,
                    "exports": dict(sorted(im["exports"].items()))})
    return {"v": 0, "images": out, "skipped_pseudo_libraries": skipped, "trap": structure["trap"]}


def summary(p):
    imgs = []
    for im in p["images"]:
        names = "\n".join("%s %s" % kv for kv in im["exports"].items()).encode()
        kinds = {}
        for k in im["exports"].values():
            kinds[k] = kinds.get(k, 0) + 1
        imgs.append({"install_name": im["install_name"], "compat": im["compat"], "current": im["current"],
                     "reexports": im["reexports"], "bundle": im["bundle"], "umbrella": im["umbrella"],
                     "exports": len(im["exports"]), "stub_kinds": kinds,
                     "exports_sha256": hashlib.sha256(names).hexdigest()})
    total = sum(i["exports"] for i in imgs)
    return {"v": 0, "what": "Summary of the L03 layout plan (tools/layout.py plan). Full export lists are rebuilt from E04 into OUT/plan.json.",
            "inputs_sha256": {str(x.relative_to(REPO)): hashlib.sha256(x.read_bytes()).hexdigest() for x in (MATRIX, VERSIONS, STRUCTURE, L04)},
            "images": imgs, "totals": {"images": len(imgs), "exports": total,
                                       "frameworks": sum(1 for i in imgs if i["bundle"]),
                                       "umbrellas": sum(1 for i in imgs if i["reexports"])},
            "skipped_pseudo_libraries": p["skipped_pseudo_libraries"]}


# ---- build ---------------------------------------------------------------------

def q(sym):
    if '"' in sym or "\\" in sym or "\n" in sym:
        raise ValueError("unquotable symbol " + repr(sym))
    return '"' + sym + '"'


def cstr(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'


def asm(im, trap, skip):
    code = [s for s, k in im["exports"].items() if k == "code" and s not in skip]
    data = [s for s, k in im["exports"].items() if k == "data" and s not in skip]
    L = ["// L03 generated stubs for %s. Original, Apache-2.0." % im["install_name"],
         "\t.section __TEXT,__text,regular,pure_instructions", "\t.p2align 2"]
    for i, s in enumerate(code):
        L += ["\t.globl %s" % q(s), "%s:" % q(s), "\tadrp x1, Ls%d@PAGE" % i, "\tadd x1, x1, Ls%d@PAGEOFF" % i, "\tb Ltrap"]
    if code:
        # x1 = symbol name. Never returns: write, abort_with_payload, exit loop, brk.
        L += ["Ltrap:", "\tmov x19, x1", "\tmov x20, #0",
              "1:\tldrb w3, [x19, x20]", "\tcbz w3, 2f", "\tadd x20, x20, #1", "\tb 1b",
              "2:\tadrp x1, Lpre@PAGE", "\tadd x1, x1, Lpre@PAGEOFF", "\tmov x2, #%d" % len("tirol: unimplemented "), "\tbl Lwrite",
              "\tmov x1, x19", "\tmov x2, x20", "\tbl Lwrite",
              "\tadrp x1, Lsuf@PAGE", "\tadd x1, x1, Lsuf@PAGEOFF", "\tmov x2, #%d" % len(" (%s)\n" % im["install_name"]), "\tbl Lwrite",
              "\tmov x0, #%d" % trap["namespace"], "\tmov x1, #%d" % trap["code"],
              "\tadrp x2, Lpay@PAGE", "\tadd x2, x2, Lpay@PAGEOFF", "\tmov x3, #%d" % len(trap["payload"]),
              "\tmov x4, x19", "\tmov x5, #0", "\tmov x16, #%d" % trap["abort_with_payload"], "\tsvc %s" % trap["svc"],
              "3:\tmov x0, #%d" % trap["exit_status"], "\tmov x16, #%d" % trap["exit"], "\tsvc %s" % trap["svc"],
              "\tbrk #0x1", "\tb 3b",
              "Lwrite:\tmov x0, #2", "\tmov x16, #%d" % trap["write"], "\tsvc %s" % trap["svc"], "\tret",
              "\t.section __TEXT,__cstring,cstring_literals",
              "Lpre:\t.asciz %s" % cstr("tirol: unimplemented "),
              "Lsuf:\t.asciz %s" % cstr(" (%s)\n" % im["install_name"]),
              "Lpay:\t.asciz %s" % cstr(trap["payload"])]
        for i, s in enumerate(code):
            L.append("Ls%d:\t.asciz %s" % (i, cstr(s)))
    for s in data:
        L += ["\t.globl %s" % q(s), "\t.zerofill __DATA,__bss,%s,%d,3" % (q(s), data_size(s))]
    return "\n".join(L) + "\n"


def run(cmd):
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode != 0:
        raise SystemExit("FAILED %s\n%s%s" % (" ".join(cmd), r.stdout, r.stderr))
    return r.stdout


def defined_names(obj):
    out = run(["llvm-nm", "-g", "-U", "-j", "--defined-only", str(obj)])
    return set(out.split())


def build(out, drop=(), providers=(), p=None):
    out = Path(out)
    if out.exists():
        shutil.rmtree(out)
    root, work = out / "root", out / "work"
    root.mkdir(parents=True)
    work.mkdir()
    dropset = set()
    for d in drop:
        lib, _, sym = d.rpartition(":")
        dropset.add((lib, sym))
    p = p or plan(drop=dropset)
    prov = {}
    for spec in providers:
        inst, _, obj = spec.partition("=")
        prov.setdefault(inst, []).append(Path(obj).resolve())
    by = {im["install_name"]: im for im in p["images"]}
    built = {}

    def fs(install):
        return root / install.lstrip("/")

    def link(install, stack=()):
        if install in built:
            return built[install]
        if install in stack:
            raise SystemExit("re-export cycle at " + install)
        im = by[install]
        subs = [link(s, stack + (install,)) for s in im["reexports"]]
        objs = prov.get(install, [])
        have = set()
        for o in objs:
            have |= defined_names(o)
        im["provided"] = sorted(set(im["exports"]) & have)
        stem = hashlib.sha256(install.encode()).hexdigest()[:16]
        s_path, o_path = work / (stem + ".s"), work / (stem + ".o")
        s_path.write_text(asm(im, p["trap"], have))
        run(["clang", "--target=" + TARGET, "-c", str(s_path), "-o", str(o_path)])
        dest = fs(im.get("file", install))
        dest.parent.mkdir(parents=True, exist_ok=True)
        cmd = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0", "-dylib",
               "-install_name", im.get("id", install), "-compatibility_version", im["compat"], "-current_version", im["current"],
               "-no_adhoc_codesign", "-syslibroot", str(root), "-o", str(dest), str(o_path)] + [str(o) for o in objs]
        for s in subs:
            cmd += ["-reexport_library", str(s)]
        run(cmd)
        built[install] = dest
        return dest

    for install in sorted(by):
        link(install)
    # Framework bundles: Versions/Current, top-level symlinks, Info.plist.
    for im in p["images"]:
        b = im["bundle"]
        if not b:
            continue
        fw = fs(b["root"])
        vdir = fw / "Versions" / b["version"]
        (vdir / "Resources").mkdir(parents=True, exist_ok=True)
        info = {"CFBundleDevelopmentRegion": "English", "CFBundleExecutable": b["name"],
                "CFBundleIdentifier": b["identifier"], "CFBundleInfoDictionaryVersion": "6.0",
                "CFBundleName": b["name"], "CFBundlePackageType": "FMWK",
                "CFBundleShortVersionString": im["current"], "CFBundleSignature": "????",
                "CFBundleVersion": im["current"]}
        (vdir / "Resources" / "Info.plist").write_bytes(plistlib.dumps(info, sort_keys=True))
        links = {fw / "Versions" / "Current": b["version"], fw / b["name"]: "Versions/Current/" + b["name"],
                 fw / "Resources": "Versions/Current/Resources"}
        if (vdir / "Frameworks").is_dir():
            links[fw / "Frameworks"] = "Versions/Current/Frameworks"
        for l, t in links.items():
            if not l.is_symlink():
                os.symlink(t, l)
    shutil.rmtree(work)
    (out / "plan.json").write_text(json.dumps(p, indent=1, sort_keys=True) + "\n")
    rows = []
    for dp, dns, fns in os.walk(root):
        for n in sorted(dns + fns):
            f = Path(dp) / n
            rel = "/" + str(f.relative_to(root))
            if f.is_symlink():
                rows.append("%s\tlink\t%s" % (rel, os.readlink(f)))
            elif f.is_file():
                rows.append("%s\tfile\t%s" % (rel, hashlib.sha256(f.read_bytes()).hexdigest()))
    (out / "MANIFEST.tsv").write_text("\n".join(sorted(rows)) + "\n")
    return p


def main(argv):
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    a1 = sub.add_parser("plan")
    a1.add_argument("--check", action="store_true")
    a2 = sub.add_parser("build")
    a2.add_argument("out")
    a2.add_argument("--drop", action="append", default=[], help="INSTALL_NAME:SYMBOL to leave out (negative control)")
    a2.add_argument("--provider", action="append", default=[], help="INSTALL_NAME=OBJECT with real implementations")
    a = ap.parse_args(argv)
    if a.cmd == "plan":
        text = json.dumps(summary(plan()), indent=1, sort_keys=True) + "\n"
        if a.check:
            if SUMMARY.read_text() != text:
                print("DRIFT vectors/layout.json", file=sys.stderr)
                return 1
            print("layout.json matches inputs")
            return 0
        SUMMARY.write_text(text)
        print("wrote", SUMMARY.relative_to(HERE))
        return 0
    p = build(a.out, a.drop, a.provider)
    n = sum(len(i["exports"]) for i in p["images"])
    print("built %d images, %d exports into %s" % (len(p["images"]), n, a.out))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
