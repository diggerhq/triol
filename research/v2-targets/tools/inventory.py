#!/usr/bin/env python3
"""Inventory pinned corpus archives (original, stdlib + 7zz/tar + llvm-nm).

For each app: verify the archive digest, extract it into a temporary
directory, find the bundle (or CLI executables), read every Mach-O image's
arm64 slice with tools/macho.py, resolve each install name to either an
image inside the bundle or a known system library (frameworks.json), and
count imported symbols per library. llvm-nm is a second, independent reader:
its undefined-symbol list per library must agree with ours, or the app fails.

Usage:
  inventory.py [--cache DIR] [--out DIR] [--write] [--archive FILE] [ID ...]
    default     compare with committed inventory/<id>.json, exit 1 on drift
    --write     rewrite inventory/<id>.json
    --out DIR   write <id>.detail.json and per-image names in <id>.binds.json
    --archive   inventory one local archive as a fabricated entry (no pin)
    --kind K    with --archive: app (default) or cli
    --registry  use another reviewed install-name list (private holdout screening)
Rejections print `REJECT <id> <CODE>: reason` and exit 1.
"""
import hashlib
import json
import os
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE)
import acquire  # noqa: E402
import macho  # noqa: E402
from macho import Reject  # noqa: E402

REGISTRY = os.path.join(ROOT, "frameworks.json")
INV_DIR = os.path.join(ROOT, "inventory")
SYSTEM_PREFIXES = ("/System/Library/", "/usr/lib/")


def canon(obj):
    return json.dumps(obj, sort_keys=True, separators=(",", ":")).encode()


def load_registry(path=REGISTRY):
    reg = json.load(open(path))
    return reg["install_names"]


# ---------------------------------------------------------------- extraction

def sevenzip():
    """Full 7-Zip (with DMG/HFS/APFS handlers): 7zz upstream, 7z on Debian."""
    for name in ("7zz", "7z"):
        if shutil.which(name):
            return name
    raise Reject("EXTRACT", "7-Zip (7zz or 7z) not installed")


def extract(archive, dest):
    name = archive.lower()
    if name.endswith((".tbz", ".tar.bz2", ".tar.gz", ".tgz", ".tar.xz", ".tar")):
        r = subprocess.run(["tar", "-xf", archive, "-C", dest, "--no-same-owner", "--no-same-permissions"],
                           capture_output=True, text=True)
        if r.returncode:
            raise Reject("EXTRACT", r.stderr.strip()[:300])
        return
    if not name.endswith((".zip", ".dmg")):
        raise Reject("EXTRACT", f"unsupported archive type {os.path.basename(archive)}")
    r = subprocess.run([sevenzip(), "x", "-snl", "-y", "-bd", f"-o{dest}", archive], capture_output=True, text=True)
    errs = [l for l in r.stderr.splitlines() if l.startswith("ERROR")]
    # 7-Zip refuses symlinks that point through other links (man page aliases);
    # that is a safety feature, not a damaged archive. Anything else fails.
    bad = [l for l in errs if "Dangerous link" not in l]
    if r.returncode not in (0, 2) or bad:
        raise Reject("EXTRACT", (bad or [r.stderr.strip()])[0][:300])


def walk_files(root):
    """Regular files under root, never following symlinks. Sorted."""
    out = []
    for d, dirs, files in os.walk(root, followlinks=False):
        dirs.sort()
        for f in sorted(files):
            p = os.path.join(d, f)
            if os.path.isfile(p) and not os.path.islink(p):
                out.append(p)
    return out


def inside(root, path):
    r = os.path.realpath(root)
    p = os.path.realpath(path)
    return p == r or p.startswith(r + os.sep)


# ---------------------------------------------------------------- bundle

def find_bundle(root, entry):
    want = entry.get("bundle")
    apps = []
    for d, dirs, _files in os.walk(root, followlinks=False):
        for x in sorted(dirs):
            if x.endswith(".app") and os.path.isfile(os.path.join(d, x, "Contents", "Info.plist")):
                apps.append(os.path.join(d, x))
        dirs[:] = [x for x in dirs if not x.endswith(".app") and not os.path.islink(os.path.join(d, x))]
    if want:
        apps = [a for a in apps if os.path.basename(a) == want]
    if entry.get("kind") == "cli":
        return None
    if len(apps) != 1:
        raise Reject("BUNDLE", f"expected one top-level .app, found {[os.path.relpath(a, root) for a in apps]}")
    return apps[0]


def read_plist(path):
    try:
        with open(path, "rb") as f:
            return plistlib.load(f)
    except Exception as e:
        raise Reject("MALFORMED", f"{os.path.basename(path)}: {e}")


def bundle_facts(app):
    pl = read_plist(os.path.join(app, "Contents", "Info.plist"))
    doc_types = pl.get("CFBundleDocumentTypes") or []
    return pl, {
        "bundle_id": pl.get("CFBundleIdentifier"),
        "version": pl.get("CFBundleShortVersionString"),
        "build": pl.get("CFBundleVersion"),
        "executable": pl.get("CFBundleExecutable"),
        "min_os_plist": pl.get("LSMinimumSystemVersion"),
        "principal_class": pl.get("NSPrincipalClass"),
        "main_nib": pl.get("NSMainNibFile"),
        "main_storyboard": pl.get("NSMainStoryboardFile"),
        "document_types": len(doc_types) if isinstance(doc_types, list) else 0,
        "ui_element": bool(pl.get("LSUIElement")),
    }


# ---------------------------------------------------------------- resolution

def expand(name, image_path, exe_dir, rpaths, root):
    """Candidate absolute paths (inside the extraction) or system paths."""
    loader = os.path.dirname(image_path)

    def sub(p):
        if p.startswith("@executable_path"):
            return exe_dir + p[len("@executable_path"):] if exe_dir else None
        if p.startswith("@loader_path"):
            return loader + p[len("@loader_path"):]
        return p

    if name.startswith("@rpath/"):
        cands = []
        for rp in rpaths:
            base = sub(rp)
            if base:
                cands.append(os.path.normpath(os.path.join(base, name[len("@rpath/"):])))
        return cands
    s = sub(name)
    return [os.path.normpath(s)] if s else []


def resolve(name, kind, image_path, exe_dir, rpaths, root, images, registry):
    """-> ('embedded', relpath) | ('system', install_name) ; raises Reject."""
    for c in expand(name, image_path, exe_dir, rpaths, root):
        if c.startswith(root + os.sep):
            real = os.path.realpath(c)
            if inside(root, real) and real in images:
                return "embedded", os.path.relpath(real, root)
        elif c.startswith(SYSTEM_PREFIXES):
            if c in registry:
                return "system", c
    # Absolute system install names not in the registry.
    if name.startswith(SYSTEM_PREFIXES):
        raise Reject("UNKNOWN_FRAMEWORK", f"{os.path.relpath(image_path, root)} links {name}, which is not in frameworks.json")
    if kind == "weak":
        return "missing-weak", name
    raise Reject("UNRESOLVED_DYLIB", f"{os.path.relpath(image_path, root)} links {name}; not found in the bundle or the registry")


# ---------------------------------------------------------------- second reader

def short_names(install):
    """Names llvm-nm may print for an install name: the framework name, or
    the dylib leaf with `.dylib` and some or all dotted version parts removed."""
    m = re.search(r"/([^/]+)\.framework/", install)
    if m:
        return {m.group(1)}
    leaf = install.rsplit("/", 1)[-1]
    if leaf.endswith(".dylib"):
        leaf = leaf[:-len(".dylib")]
    parts = leaf.split(".")
    return {".".join(parts[:i]) for i in range(1, len(parts) + 1)}


NM_LINE = re.compile(r"^\s*\(undefined(?: \[lazy bound\])?\) (?:weak )?external (\S+)(?: \((?:from (\S+)|dynamically looked up)\))?")


CHAINED_IMPORT = re.compile(r"^\s*lib_ordinal = (-?\d+) \((.*)\)\n\s*weak_import = \d\n\s*name_offset = \d+ \((.*)\)$", re.M)


def llvm_run(tool, path):
    r = None
    for arch in ("arm64", "arm64e"):  # fat files whose only arm64 slice is arm64e
        r = subprocess.run(tool + [f"--arch={arch}", path], capture_output=True, text=True)
        if not r.returncode:
            return r.stdout
    raise Reject("READER", f"{tool[0]} failed on {os.path.basename(path)}: {r.stderr.strip()[:200]}")


def nm_imports(path):
    """The second reader: LLVM's view of the imports. llvm-nm covers the
    symbol table and dyld-info binds; llvm-objdump --chained-fixups lists the
    chained-fixup import table, which llvm-nm does not read."""
    out = {}
    for line in llvm_run(["llvm-nm", "-m", "-u"], path).splitlines():
        m = NM_LINE.match(line)
        if m:
            out.setdefault(m.group(1), m.group(2) or "")
    fx = llvm_run(["llvm-objdump", "--macho", "--chained-fixups"], path)
    for ordv, lib, name in CHAINED_IMPORT.findall(fx):
        o = int(ordv)
        out.setdefault(name, lib if o > 0 else ("executable" if o == -1 else ""))
    return sorted(out.items())


def special_nm_name(lib):
    return {"@dynamic-lookup": "", "@weak-lookup": "", "@self": "", "@executable": "executable"}.get(lib)


def compare_readers(ours, theirs):
    """ours: import dicts; theirs: (name, short) from llvm-nm. Returns a list
    of disagreements (empty when both readers see the same imports bound to
    the same libraries)."""
    mine = {i["name"]: i["lib"] for i in ours}
    other = dict(theirs)
    diffs = []
    for n in sorted(set(mine) ^ set(other)):
        diffs.append((n, "ours" if n in mine else "llvm-nm"))
    for n in sorted(set(mine) & set(other)):
        lib = mine[n]
        sp = special_nm_name(lib)
        ok = other[n] == sp if sp is not None else other[n] in short_names(lib)
        if not ok:
            diffs.append((n, f"ours {lib} vs llvm-nm {other[n]}"))
    if len(theirs) != len(other) or len(ours) != len(mine):
        diffs.append(("<duplicate undefined symbol names>", ""))
    return diffs


# ---------------------------------------------------------------- inventory

def classify(sym):
    if sym.startswith(("_OBJC_CLASS_$_", "_OBJC_METACLASS_$_")):
        return "objc_class"
    if sym.startswith("_OBJC_IVAR_$_"):
        return "objc_ivar"
    if sym.startswith(("_$s", "_$S", "_$e")):
        return "swift"
    return "c"


def role(rel):
    parts = rel.split(os.sep)
    if any(p.endswith(".xpc") for p in parts):
        return "xpc"
    if any(p.endswith((".appex", ".plugin", ".bundle", ".spoon", ".qlgenerator", ".mdimporter")) for p in parts):
        return "plugin"
    if any(p.endswith(".framework") for p in parts):
        return "framework"
    if parts and parts[-1].endswith(".dylib"):
        return "dylib"
    return "executable"


def inventory_tree(root, entry, registry, second_reader=True, bind_names=None):
    app = find_bundle(root, entry)
    facts, pl = {}, None
    scan = app or root
    if app:
        pl, facts = bundle_facts(app)
    files = walk_files(scan)
    images, metallibs = {}, []
    for f in files:
        with open(f, "rb") as fh:
            head = fh.read(8)
        if head[:4] == b"MTLB":
            metallibs.append({"path": os.path.relpath(f, scan), "size": os.path.getsize(f)})
            continue
        if not macho.is_macho(head):
            if f.endswith(".metallib"):
                metallibs.append({"path": os.path.relpath(f, scan), "size": os.path.getsize(f), "magic": head[:4].hex()})
            continue
        data = open(f, "rb").read()
        try:
            images[os.path.realpath(f)] = macho.read(data)
        except Reject as r:
            if r.code in ("NO_ARM64",) and f != main_path(app, facts, scan):
                images[os.path.realpath(f)] = {"skipped": r.code}
                continue
            raise Reject(r.code, f"{os.path.relpath(f, scan)}: {r}")
    main = main_path(app, facts, scan)
    if app:
        if not main or os.path.realpath(main) not in images:
            raise Reject("BUNDLE", f"main executable {facts.get('executable')} missing or not Mach-O")
        mains = [os.path.realpath(main)]
    else:
        mains = [p for p, im in images.items() if im.get("filetype") == "execute"]
        want = entry.get("executable")
        if want:
            mains = [p for p in mains if os.path.basename(p) == want]
        if len(mains) != 1:
            raise Reject("BUNDLE", f"expected one CLI executable, found {[os.path.relpath(p, scan) for p in mains]}")
    main_real = mains[0]
    if "skipped" in images[main_real]:
        raise Reject("NO_ARM64", "main executable has no arm64 slice")
    main_img = images[main_real]
    exe_dir = os.path.dirname(main_real)
    main_rpaths = main_img["rpaths"]

    per_lib = {}
    detail = {"images": {}}
    classes, selectors, swift = set(), set(), set()
    embedded_sys_links = set()
    skipped = []
    for p in sorted(images):
        im = images[p]
        rel = os.path.relpath(p, scan)
        if "skipped" in im:
            skipped.append({"path": rel, "reason": im["skipped"]})
            continue
        host = loading_executable(p, im, images, main_real)
        own_exe = os.path.dirname(host)
        host_rpaths = images[host]["rpaths"]
        rpaths = im["rpaths"] + [r for r in host_rpaths if r not in im["rpaths"]]
        libmap = {}
        for d in im["dylibs"]:
            how, target = resolve(d["name"], d["kind"], p, own_exe, rpaths, scan, images, registry)
            libmap[d["name"]] = (how, target)
            if how == "system":
                embedded_sys_links.add(target)
        if second_reader:
            diffs = compare_readers(im["imports"], nm_imports(p))
            if diffs:
                raise Reject("READERS_DISAGREE", f"{rel}: {len(diffs)} differences, first {diffs[:3]}")
        for imp in im["imports"]:
            lib = imp["lib"]
            how, target = libmap.get(lib, ("special", lib))
            if how == "embedded":
                continue  # internal to the bundle; counted by the image that defines it
            key = target
            c = per_lib.setdefault(key, {"total": 0, "objc_class": 0, "objc_ivar": 0, "swift": 0, "c": 0, "weak": 0})
            k = classify(imp["name"])
            c["total"] += 1
            c[k] += 1
            c["weak"] += imp["weak"]
            if k == "objc_class" and imp["name"].startswith("_OBJC_CLASS_$_"):
                classes.add(imp["name"][len("_OBJC_CLASS_$_"):])
            if k == "swift":
                swift.add(imp["name"])
        selectors.update(im["selectors"])
        if bind_names is not None:
            bind_names[rel] = im["bind_names"]
        detail["images"][rel] = {
            "role": role(rel), "filetype": im["filetype"], "arches": im["arches"], "minos": im["minos"],
            "dylibs": [{**d, "resolved": list(libmap[d["name"]])} for d in im["dylibs"]],
            "imports": im["imports"], "selectors": im["selectors"],
        }
    sig = main_img["signature"] or {"kind": "unsigned", "flags": [], "team_id": None, "entitlements": None}
    system_libs = sorted(per_lib)
    links = set(system_libs)
    fw = lambda n: any(l.startswith(f"/System/Library/Frameworks/{n}.framework/") for l in links)
    # Which images (outside the Sparkle updater, which every Sparkle app
    # carries) use WKWebView or Metal: that decides G10/G11 eligibility.
    def users(pred):
        out = []
        for rel, im in detail["images"].items():
            if "Sparkle.framework/" in rel:
                continue
            if any(pred(i) for i in im["imports"]):
                out.append(rel)
        return sorted(out)

    wk_users = users(lambda i: i["name"] == "_OBJC_CLASS_$_WKWebView")
    metal_users = users(lambda i: "/Metal.framework/" in i["lib"] and i["name"].startswith("_MTL"))
    gates = []
    if app is None:
        gates.append("G6")
    else:
        gates.append("G9")
        if metallibs or metal_users:
            gates.append("G10")
        if wk_users:
            gates.append("G11")
    summary = {
        "v": 0,
        "id": entry["id"],
        "archive_sha256": entry.get("sha256"),
        "bundle": (os.path.relpath(app, root) if app else None),
        **({"info": facts} if app else {"executable": os.path.relpath(main_real, scan)}),
        "main": {
            "arches": main_img["arches"], "subtype": main_img["subtype"], "minos": main_img["minos"],
            "sdk": main_img["sdk"], "fixups": main_img["fixups"],
            "signature": {"kind": sig["kind"], "flags": sig["flags"], "team_id": sig.get("team_id")},
            "entitlements": sig.get("entitlements") or {},
        },
        "images": {
            "count": len([i for i in images.values() if "skipped" not in i]),
            "skipped": skipped,
            "by_role": count_roles(detail["images"]),
        },
        "frameworks": {k: per_lib[k] for k in system_libs},
        "totals": {
            "system_libraries": len(system_libs),
            "imports": sum(v["total"] for v in per_lib.values()),
            "objc_classes_referenced": len(classes),
            "objc_selectors_referenced": len(selectors),
            "objc_classes_defined": sum(i["objc_defined_classes"] for i in images.values() if "skipped" not in i),
            "swift_symbols_imported": len(swift),
        },
        "uses": {
            "swiftui": fw("SwiftUI"), "appkit": fw("AppKit"), "webkit": fw("WebKit"),
            "metal": fw("Metal"), "swift": any(l.startswith("/usr/lib/swift/") for l in links),
            "wkwebview_images": wk_users, "metal_device_images": metal_users,
        },
        "metallibs": sorted(metallibs, key=lambda m: m["path"]),
        "eligible_gates": gates,
    }
    detail["summary_sha256"] = hashlib.sha256(canon(summary)).hexdigest()
    summary["detail_sha256"] = hashlib.sha256(canon(detail)).hexdigest()
    return summary, detail


def loading_executable(path, im, images, main_real):
    """The executable that loads this image: itself when it is one, else the
    executable of the nearest enclosing .app/.xpc/.appex bundle, else the
    main executable. Its directory is @executable_path; its LC_RPATHs apply."""
    if im["filetype"] == "execute":
        return path
    d = os.path.dirname(path)
    while len(d) > 1:
        if d.endswith((".app", ".xpc", ".appex")):
            macos = os.path.join(d, "Contents", "MacOS")
            exes = [q for q, i in images.items() if os.path.dirname(q) == macos
                    and "skipped" not in i and i["filetype"] == "execute"]
            if len(exes) == 1:
                return exes[0]
        d = os.path.dirname(d)
    return main_real


def main_path(app, facts, scan):
    if not app or not facts.get("executable"):
        return None
    return os.path.join(app, "Contents", "MacOS", facts["executable"])


def count_roles(imgs):
    out = {}
    for v in imgs.values():
        out[v["role"]] = out.get(v["role"], 0) + 1
    return dict(sorted(out.items()))


def inventory_archive(entry, archive, registry, second_reader=True, bind_names=None):
    acquire.verify(entry, archive) if entry.get("sha256") else None
    tmp = tempfile.mkdtemp(prefix=f"e01-{entry['id']}-")
    try:
        extract(archive, tmp)
        return inventory_tree(os.path.realpath(tmp), entry, registry, second_reader, bind_names)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def main(argv):
    args = argv[1:]
    opts = {"--cache": acquire.default_cache(), "--out": None, "--archive": None, "--registry": REGISTRY, "--kind": "app"}
    for k in list(opts):
        if k in args:
            i = args.index(k)
            opts[k] = args[i + 1]
            del args[i:i + 2]
    write = "--write" in args
    if write:
        args.remove("--write")
    no_nm = "--no-second-reader" in args
    if no_nm:
        args.remove("--no-second-reader")
    registry = load_registry(opts["--registry"])
    if opts["--archive"]:
        entry = {"id": os.path.basename(opts["--archive"]), "kind": opts["--kind"]}
        try:
            s, _d = inventory_archive(entry, opts["--archive"], registry, not no_nm)
        except Reject as r:
            print(f"REJECT {entry['id']} {r}")
            return 1
        json.dump(s, sys.stdout, indent=1)
        print()
        return 0
    corpus = json.load(open(acquire.CORPUS))
    bad = 0
    for e in corpus["apps"]:
        if args and e["id"] not in args:
            continue
        try:
            path = acquire.fetch(e, opts["--cache"])
            bind_names = {}
            s, d = inventory_archive(e, path, registry, not no_nm, bind_names)
        except Reject as r:
            print(f"REJECT {e['id']} {r}")
            bad += 1
            continue
        target = os.path.join(INV_DIR, f"{e['id']}.json")
        text = json.dumps(s, indent=1, sort_keys=True) + "\n"
        if opts["--out"]:
            os.makedirs(opts["--out"], exist_ok=True)
            with open(os.path.join(opts["--out"], f"{e['id']}.detail.json"), "w") as f:
                json.dump(d, f, sort_keys=True)
            with open(os.path.join(opts["--out"], f"{e['id']}.binds.json"), "w") as f:
                json.dump(bind_names, f, sort_keys=True)
        if write:
            os.makedirs(INV_DIR, exist_ok=True)
            with open(target, "w") as f:
                f.write(text)
            print(f"WROTE {e['id']} images={s['images']['count']} libs={s['totals']['system_libraries']} "
                  f"imports={s['totals']['imports']} gates={','.join(s['eligible_gates'])}")
        else:
            old = open(target).read() if os.path.exists(target) else None
            if old != text:
                print(f"DRIFT {e['id']}: regenerated inventory differs from inventory/{e['id']}.json")
                bad += 1
            else:
                print(f"SAME {e['id']} detail {s['detail_sha256'][:16]}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
