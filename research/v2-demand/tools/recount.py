#!/usr/bin/env python3
"""E04 independent recount (original; stdlib + 7-Zip/tar + llvm-objdump).

Recounts, straight from E01's pinned archives, which system symbols each app
binds at load, the way dyld sees them: `llvm-objdump --macho --dyld-info`
(chained fixups) or, for images that use bind opcodes, `--bind` and
`--lazy-bind`. Shares no code with E01's readers or with demand.py, then
compares the result with matrix.tsv: every (app, library, symbol) cell and
every per-symbol app count must agree.

Selectors are not bound by dyld and are not part of this recount.

Usage:
  recount.py --e01 DIR [--cache DIR] [--matrix FILE] [--exclude ID ...]
"""
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SYSTEM = ("/System/", "/usr/lib/")
MH_MAGICS = {b"\xcf\xfa\xed\xfe", b"\xce\xfa\xed\xfe", b"\xca\xfe\xba\xbe", b"\xca\xfe\xba\xbf"}


def objdump():
    for n in ("llvm-objdump-19", "llvm-objdump"):
        p = shutil.which(n)
        if p:
            return p
    for d in ("/usr/lib/llvm-19/bin",):
        if os.path.exists(os.path.join(d, "llvm-objdump")):
            return os.path.join(d, "llvm-objdump")
    sys.exit("recount.py: llvm-objdump not found")


def sevenzip():
    for n in ("7zz", "7z"):
        if shutil.which(n):
            return n
    sys.exit("recount.py: 7-Zip not found")


def unpack(archive, dest):
    if archive.endswith((".zip", ".dmg")):
        subprocess.run([sevenzip(), "x", "-snl", "-y", "-bd", f"-o{dest}", archive],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    else:
        subprocess.run(["tar", "-xf", archive, "-C", dest, "--no-same-owner"], check=True)


def machos(root):
    """Real paths of Mach-O files under root (symlinks not followed)."""
    seen = []
    for d, dirs, files in os.walk(root):
        dirs.sort()
        for f in sorted(files):
            p = os.path.join(d, f)
            if os.path.islink(p) or not os.path.isfile(p):
                continue
            with open(p, "rb") as fh:
                if fh.read(4) in MH_MAGICS:
                    seen.append(os.path.realpath(p))
    return sorted(set(seen))


def run(args):
    r = subprocess.run([objdump(), "--macho"] + args, capture_output=True, text=True)
    return r.returncode, r.stdout


def arch_of(path):
    for a in ("arm64", "arm64e"):
        rc, out = run(["--private-header", "--arch", a, path])
        if rc == 0 and "MH_MAGIC" in out:
            return a
    return None


def shorts(install):
    """Names llvm-objdump may print for a dylib: the framework name, or the
    leaf without `.dylib` and without some or all of its dotted suffixes."""
    m = re.search(r"/([^/]+)\.framework/", install)
    if m:
        return {m.group(1)}
    leaf = install.rsplit("/", 1)[-1]
    if leaf.endswith(".dylib"):
        leaf = leaf[:-6]
    parts = leaf.split(".")
    return {".".join(parts[:i]) for i in range(1, len(parts) + 1)}


def dylibs(path, arch):
    _, out = run(["--dylibs-used", "--arch", arch, path])
    names = []
    for line in out.splitlines()[1:]:
        m = re.match(r"^\s+(\S.*?) \(compatibility version", line)
        if m:
            names.append(m.group(1))
    return names


def binds(path, arch):
    """[(dylib short name, symbol)] from dyld's bind information."""
    out = []
    _, txt = run(["--dyld-info", "--arch", arch, path])
    for line in txt.splitlines():
        f = line.split()
        if len(f) >= 8 and f[4] in ("bind", "weak-bind"):
            out.append((f[6], f[7]))
    if out:
        return out
    for flag, col in (("--bind", 5), ("--lazy-bind", 3)):
        _, txt = run([flag, "--arch", arch, path])
        for line in txt.splitlines():
            f = line.split()
            if len(f) > col + 1 and f[0].startswith("__"):
                out.append((f[col], f[col + 1]))
    return out


def resolve(install, files):
    """System install name, 'embedded', or the unresolved name."""
    if install.startswith(SYSTEM):
        return install
    leaf = install.split("/", 1)[1] if "/" in install else install
    # @rpath/X.framework/Versions/A/X, @rpath/libfoo.dylib, @loader_path/../Frameworks/...
    tail = leaf.split("/")[-1]
    if any(f.endswith("/" + tail) for f in files):
        return "embedded"
    if install.startswith("@rpath/libswift"):
        return "/usr/lib/swift/" + tail
    return install


NM_LINE = re.compile(r"^\s*\(undefined(?: \[lazy bound\])?\) (?:weak )?external (\S+)(?: \((?:from (\S+)|dynamically looked up)\))?")


def undefined(path, arch):
    """{symbol: dylib short name or None} from the symbol table (llvm-nm)."""
    tool = objdump().replace("objdump", "nm")
    r = subprocess.run([tool, "-m", "-u", "--arch", arch, path], capture_output=True, text=True)
    out = {}
    for line in r.stdout.splitlines():
        m = NM_LINE.match(line)
        if m:
            out[m.group(1)] = m.group(2)
    return out


def recount_tree(scan):
    """-> (bound, unbound): sets of (library, symbol). bound is what dyld
    binds at load; unbound is what the symbol table leaves undefined with no
    fixup or bind entry (dyld never looks it up)."""
    files = machos(scan)
    bound, unbound = set(), set()
    for p in files:
        arch = arch_of(p)
        if not arch:
            continue
        by_short = {}
        for l in dylibs(p, arch):
            for n in shorts(l):
                by_short.setdefault(n, []).append(l)
        und = undefined(p, arch)

        def lib_of(short_name):
            cands = by_short.get(short_name)
            if not cands or len(set(cands)) != 1:
                raise SystemExit(f"recount.py: {p}: dylib {short_name!r} not one load command ({cands})")
            return resolve(cands[0], files)

        seen = set()
        for lib, sym in binds(p, arch):
            seen.add(sym)
            if lib == "flat-namespace":
                target = "@dynamic-lookup"
            elif lib == "weak":
                # Weak-definition lookup: dyld coalesces across images; the
                # symbol table names the library the linker found it in.
                target = lib_of(und[sym]) if und.get(sym) else "@weak-lookup"
            elif lib in ("this-image", "main-executable"):
                continue
            else:
                target = lib_of(lib)
            if target != "embedded":
                bound.add((target, sym))
        for sym, lib in und.items():
            if sym in seen:
                continue
            target = lib_of(lib) if lib else "@dynamic-lookup"
            if target != "embedded":
                unbound.add((target, sym))
    return bound, unbound - bound


def recount_app(e, inv, cache):
    d = os.path.join(cache, e["id"])
    arch = [f for f in os.listdir(d) if not f.startswith(".")]
    if len(arch) != 1:
        raise SystemExit(f"recount.py: expected one archive in {d}")
    path = os.path.join(d, arch[0])
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    if h.hexdigest() != e["sha256"]:
        raise SystemExit(f"recount.py: BAD_HASH {e['id']}")
    with tempfile.TemporaryDirectory() as t:
        unpack(path, t)
        scan = os.path.join(t, inv["bundle"]) if inv.get("bundle") else t
        return recount_tree(scan)


def main(argv):
    args = argv[1:]
    opts = {"--e01": None, "--cache": os.environ.get("TIROL_V2_CACHE", os.path.expanduser("~/.cache/tirol-v2-targets")),
            "--matrix": os.path.join(HERE, "matrix.tsv")}
    exclude = []
    i = 0
    while i < len(args):
        if args[i] == "--exclude":
            exclude.append(args[i + 1])
        elif args[i] in opts:
            opts[args[i]] = args[i + 1]
        else:
            print(__doc__, file=sys.stderr)
            return 2
        i += 2
    corpus = json.load(open(os.path.join(opts["--e01"], "corpus.json")))
    ours, loose = {}, {}
    for e in corpus["apps"]:
        if e["id"] in exclude:
            continue
        inv = json.load(open(os.path.join(opts["--e01"], "inventory", f"{e['id']}.json")))
        bound, unbound = recount_app(e, inv, opts["--cache"])
        for k in bound:
            ours.setdefault(k, set()).add(e["id"])
        for k in unbound:
            loose.setdefault(k, set()).add(e["id"])

    theirs = {}
    with open(opts["--matrix"]) as f:
        next(f)
        for line in f:
            n, _o, _k, lib, sym, ids = line.rstrip("\n").split("\t")
            s = set(ids.split(","))
            if int(n) != len(s):
                print(f"MISMATCH count column {lib} {sym}: {n} vs {len(s)} ids")
                return 1
            theirs[(lib, sym)] = s
    bad = 0
    unbound_cells = 0
    for k in sorted(set(ours) | set(theirs)):
        a, b = ours.get(k, set()), theirs.get(k, set())
        # A matrix cell the recount does not see bound is explained only when
        # the symbol table leaves that symbol undefined in that app.
        extra = b - a
        explained = extra & loose.get(k, set())
        unbound_cells += len(explained)
        if a - b or extra - explained:
            bad += 1
            if bad <= int(os.environ.get("RECOUNT_SHOW", "20")):
                print(f"MISMATCH {k[0]} {k[1]}: recount {len(a)} matrix {len(b)} "
                      f"only-recount={sorted(a - b)} only-matrix={sorted(extra - explained)}")
    cells = sum(len(v) for v in ours.values())
    if bad:
        print(f"RECOUNT FAIL {bad} of {len(set(ours) | set(theirs))} symbols differ")
        return 1
    print(f"RECOUNT OK {len(ours)} bound symbols, {cells} bound app-symbol cells agree with the matrix; "
          f"{unbound_cells} matrix cells are undefined in the symbol table but never bound (listed by E01, not looked up by dyld)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
