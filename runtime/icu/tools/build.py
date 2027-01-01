#!/usr/bin/env python3
"""Build ICU 78.3 as an arm64 Mach-O /usr/lib/libicucore.A.dylib (R04).

  build.py [--jobs N] [--update-vectors] [--host]

Everything lands in runtime/icu/build/ (ignored by Git):
  dl/        pinned upstream tarball, sha256-checked against import/icu.json
  src/       unpacked ICU (upstream, unmodified)
  obj/       arm64-apple-macosx objects
  root/usr/lib/libicucore.A.dylib, root/usr/share/icu/icudt78l.dat
  tbd/       link stubs for libSystem and libc++ (test-only, see README "Stubs")
  exports.txt, imports.json, traps.s, link.map
  host/      (--host) the same sources built for the Linux host, for the probe

The export list and import list are compared with vectors/; --update-vectors
rewrites them. Standard-library Python 3.10+, clang, ld64.lld, llvm-nm.
Original Tirol code.
"""
import argparse
import concurrent.futures as cf
import glob
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
ICU = os.path.dirname(HERE)
BUILD = os.environ.get("TIROL_ICU_BUILD", os.path.join(ICU, "build"))
SPEC = os.path.join(ICU, "import", "icu.json")
VEC = os.path.join(ICU, "vectors")
SHIM = os.path.join(ICU, "stubs", "darwin-libc", "include")
SITE = os.path.join(ICU, "stubs", "libcxx-site")

TARGET = "arm64-apple-macosx14.0"
INSTALL_NAME = "/usr/lib/libicucore.A.dylib"
CURRENT_VERSION = "78.3"       # Apple ships 78.1 (ICU_VERS.ICU_SUBVERS); ours is upstream 78.3
COMPAT_VERSION = "1"
DATA_NAME = "icudt78l"
DATA_DIR = "/usr/share/icu"
DENIED_DATA = ["brkitr/cjdict.dict"]  # IPADIC terms: excluded unless approved
TRAP_BRK = 0x5204                      # 'R' 04: R04 unsupported-entry trap
LIBSYSTEM = "/usr/lib/libSystem.B.dylib"
LIBCXX = "/usr/lib/libc++.1.dylib"
# Negative control only: the next ICU's data (Unicode 18.0), never installed.
NEGATIVE_DATA = {
    "url": "https://github.com/unicode-org/icu/releases/download/release-79.1/icu4c-79.1-data-bin-l.zip",
    "sha256": "72489fb316a60ae1c1da205866edd01b17e8fbf8354ad0615e6cc60f74e08811",
    "member": "icudt79l.dat",
}

# Apple's libicucore flags (ICU-76142.5.1.200 makefile), minus its private patches.
DEFINES = [
    "-DU_DISABLE_RENAMING=1", "-DU_SHOW_CPLUSPLUS_API=1", "-DU_SHOW_INTERNAL_API=1",
    "-DUCONFIG_NO_MF2=1", "-DU_TIMEZONE=timezone", "-DU_ENABLE_DYLOAD=0",
    f'-DU_ICU_DATA_DEFAULT_DIR="{DATA_DIR}"',
    '-DU_TIMEZONE_FILES_DIR="/var/db/timezone/icutz"',
]
CFLAGS = ["-Os", "-fPIC", "-fvisibility=hidden", "-fno-exceptions", "-fno-common",
          "-Wno-deprecated-declarations"]
CXXFLAGS = ["-std=c++17", "-fvisibility-inlines-hidden"]

# Undefined symbols that resolve in libc++ / libc++abi; everything else is libSystem.
# (___cxa_atexit is libSystem's on Darwin; ___dso_handle is made by the linker.)
CXX_RE = re.compile(r"^(__Z|___cxa_(?!atexit)|___gxx_personality|___dynamic_cast|__Unwind_)")
LINKER_MADE = {"___dso_handle"}
CAPI_RE = re.compile(r"\bU_CAPI\b([^;{]*?)\b(\w+)\s*\(", re.S)
CAPI_DATA_RE = re.compile(r"\bU_CFUNC\s+U_IMPORT\b[^;(]*?\b(\w+)\s*(?:\[[^\]]*\])?\s*;")
PARTS = {"common": "-DU_COMMON_IMPLEMENTATION", "i18n": "-DU_I18N_IMPLEMENTATION",
         "io": "-DU_IO_IMPLEMENTATION"}


def log(*a):
    print("build:", *a, flush=True)


def run(cmd, **kw):
    r = subprocess.run(cmd, capture_output=True, text=True, **kw)
    if r.returncode:
        sys.stderr.write(" ".join(cmd) + "\n" + r.stdout + r.stderr)
        raise SystemExit(f"FAILED ({r.returncode}): {cmd[0]}")
    return r.stdout


def tool(name, env):
    """Find an LLVM tool: $env, PATH, then Debian's /usr/lib/llvm-*/bin."""
    if os.environ.get(env):
        return os.environ[env]
    p = shutil.which(name)
    if p:
        return p
    for d in sorted(glob.glob("/usr/lib/llvm-*/bin"), reverse=True):
        if os.path.exists(os.path.join(d, name)):
            return os.path.join(d, name)
    raise SystemExit(f"MISSING_TOOL: {name} (set {env})")


def libcxx_include(clang):
    """libc++ headers (the L08 stand-in): $TIROL_LIBCXX_INCLUDE or next to clang."""
    if os.environ.get("TIROL_LIBCXX_INCLUDE"):
        return os.environ["TIROL_LIBCXX_INCLUDE"]
    real = os.path.realpath(clang)
    cands = [os.path.join(os.path.dirname(os.path.dirname(real)), "include", "c++", "v1")]
    cands += sorted(glob.glob("/usr/lib/llvm-*/include/c++/v1"), reverse=True)
    cands += sorted(glob.glob("/nix/store/*-libcxx-*-dev/include/c++/v1"), reverse=True)
    for c in cands:
        if os.path.exists(os.path.join(c, "__config")):
            return c
    raise SystemExit("MISSING_LIBCXX: set TIROL_LIBCXX_INCLUDE to a libc++ include/c++/v1")


def sha256_file(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def download(url, sha, override=None):
    dl = os.path.join(BUILD, "dl")
    os.makedirs(dl, exist_ok=True)
    path = override or os.path.join(dl, os.path.basename(url))
    if not os.path.exists(path):
        log("fetch", url)
        tmp = path + ".part"
        with urllib.request.urlopen(url, timeout=300) as r, open(tmp, "wb") as f:
            shutil.copyfileobj(r, f)
        os.replace(tmp, path)
    got = sha256_file(path)
    if got != sha:
        raise SystemExit(f"DIGEST_MISMATCH: {path} sha256 {got} != pinned {sha}")
    return path


def negative_data():
    """build/neg/icudt79l.dat and build/neg/as78/icudt78l.dat (same bytes, 78 name)."""
    import zipfile
    z = download(NEGATIVE_DATA["url"], NEGATIVE_DATA["sha256"], os.environ.get("TIROL_ICU79_DATA_ZIP"))
    neg = os.path.join(BUILD, "neg")
    os.makedirs(os.path.join(neg, "as78"), exist_ok=True)
    with zipfile.ZipFile(z) as zf:
        data = zf.read(NEGATIVE_DATA["member"])
    for p in (os.path.join(neg, NEGATIVE_DATA["member"]), os.path.join(neg, "as78", DATA_NAME + ".dat")):
        with open(p, "wb") as f:
            f.write(data)
    log("negative data", neg)


def fetch(spec):
    got = spec["revision"]
    tgz = download(spec["url"], got, os.environ.get("TIROL_ICU_TARBALL"))
    src = os.path.join(BUILD, "src")
    stamp = os.path.join(src, ".sha256")
    if not (os.path.exists(stamp) and open(stamp).read() == got):
        shutil.rmtree(src, ignore_errors=True)
        os.makedirs(src)
        with tarfile.open(tgz) as t:
            t.extractall(src, filter="data")
        with open(stamp, "w") as f:
            f.write(got)
    return os.path.join(src, "icu", "source")


def sources(s):
    out = []
    for part in PARTS:
        with open(os.path.join(s, part, "sources.txt")) as f:
            out += [f"{part}/{l.strip()}" for l in f if l.strip()]
    # C++ iostream operators only (no C entry points); needs libc++ localization,
    # which the L08 stand-in config turns off.
    out.remove("io/ustream.cpp")
    out.append("stubdata/stubdata.cpp")
    return out


def compile_all(s, files, flags_for, objdir, jobs):
    os.makedirs(objdir, exist_ok=True)

    def one(rel):
        obj = os.path.join(objdir, rel.replace("/", "_") + ".o")
        src = os.path.join(s, rel)
        if os.path.exists(obj) and os.path.getmtime(obj) >= os.path.getmtime(src):
            return obj
        run(flags_for(rel) + ["-c", src, "-o", obj + ".tmp"])
        os.replace(obj + ".tmp", obj)
        return obj

    with cf.ThreadPoolExecutor(jobs) as ex:
        return list(ex.map(one, files))


def part_define(rel):
    return PARTS.get(rel.split("/")[0], "-DU_COMMON_IMPLEMENTATION")


def target_flags(clang, cxx, s):
    def f(rel):
        lang = CXXFLAGS if rel.endswith(".cpp") else ["-std=c11"]
        inc = ["-nostdinc", "-nostdinc++", "-isystem", SITE, "-isystem", cxx,
               "-isystem", os.path.join(run([clang, "-print-resource-dir"]).strip(), "include"),
               "-isystem", SHIM]
        return ([clang, f"--target={TARGET}"] + inc + CFLAGS + lang + DEFINES +
                [part_define(rel), f"-I{s}/common", f"-I{s}/i18n"])
    return f


def capi_names(s):
    """Public C entry points: U_CAPI functions in the installed headers."""
    names = set()
    for part in PARTS:
        for h in glob.glob(os.path.join(s, part, "unicode", "*.h")):
            t = open(h, encoding="utf-8", errors="replace").read()
            t = re.sub(r"/\*.*?\*/", "", t, flags=re.S)
            t = re.sub(r"//[^\n]*", "", t)
            for m in CAPI_RE.finditer(t):
                if "#" not in m.group(1) and m.group(2) not in ("U_EXPORT2", "U_CALLCONV"):
                    names.add(m.group(2))
    return names


def nm(nmtool, objs):
    defined, undefined = set(), set()
    for i in range(0, len(objs), 200):
        out = run([nmtool, "-g", "-P"] + objs[i:i + 200])
        for line in out.splitlines():
            parts = line.split()
            if len(parts) < 2 or parts[0].endswith(":"):
                continue
            sym, typ = parts[0], parts[1]
            (undefined if typ == "U" else defined).add(sym)
    return defined, undefined - defined


def traps_asm(names):
    """Apple-only entry points: exported, each traps (T0 UNSUPPORTED via the kernel)."""
    lines = ["// Generated by runtime/icu/tools/build.py: Apple-only libicucore entry points.",
             f"// movz x16, #index ; brk #{TRAP_BRK:#x}  -> kernel reports icu_<index>", ".text"]
    for i, n in enumerate(names):
        lines += [".p2align 2", f".globl _{n}", f"_{n}:", f"  movz x16, #{i}",
                  f"  brk #{TRAP_BRK:#x}", "  ret"]
    return "\n".join(lines) + "\n"


def tbd(install, syms, current="1", compat="1"):
    body = ",\n                 ".join(f"'{x}'" for x in sorted(syms))
    return ("--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos ]\n"
            f"install-name: '{install}'\ncurrent-version: {current}\n"
            f"compatibility-version: {compat}\nexports:\n  - targets: [ arm64-macos ]\n"
            f"    symbols: [ {body} ]\n...\n")


def compare(name, got, update):
    p = os.path.join(VEC, name)
    text = json.dumps(got, indent=1, sort_keys=True) + "\n"
    if update:
        os.makedirs(VEC, exist_ok=True)
        with open(p, "w") as f:
            f.write(text)
        return True
    want = open(p).read() if os.path.exists(p) else ""
    if want != text:
        with open(os.path.join(BUILD, name), "w") as f:
            f.write(text)
        log(f"VECTOR_MISMATCH: {name} differs from vectors/{name} (new copy in build/{name})")
        return False
    return True


def imports_within(got, update):
    """vectors/imports.json is the union over supported toolchains (clang 19 and 21
    differ by a libc++ inline, e.g. _wcslen): a build may import less, never more."""
    p = os.path.join(VEC, "imports.json")
    want = json.load(open(p)) if os.path.exists(p) else {}
    extra = {k: sorted(set(v) - set(want.get(k, []))) for k, v in got.items()}
    extra = {k: v for k, v in extra.items() if v}
    if update:
        merged = {k: sorted(set(v) | set(want.get(k, []))) for k, v in got.items()}
        with open(p, "w") as f:
            f.write(json.dumps(merged, indent=1, sort_keys=True) + "\n")
        return True
    if extra:
        log(f"IMPORTS_GREW: not in vectors/imports.json: {extra}")
        return False
    return True


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--jobs", type=int, default=os.cpu_count() or 4)
    ap.add_argument("--update-vectors", action="store_true")
    ap.add_argument("--host", action="store_true", help="also build ICU for the host (probe)")
    ap.add_argument("--negative-data", action="store_true", help="fetch ICU 79.1 data (control)")
    a = ap.parse_args(argv)
    spec = json.load(open(SPEC))
    clang, lld = tool("clang", "TIROL_CLANG"), tool("ld64.lld", "TIROL_LD64")
    nmtool = tool("llvm-nm", "TIROL_NM")
    cxx = libcxx_include(clang)
    log("clang", run([clang, "--version"]).splitlines()[0], "| libc++", cxx)
    s = fetch(spec)
    root = os.path.join(BUILD, "root")

    # Data: upstream archive minus denied items, version-checked.
    sys.path.insert(0, HERE)
    import dat
    share = os.path.join(root, DATA_DIR.lstrip("/"))
    os.makedirs(share, exist_ok=True)
    out_dat = os.path.join(share, DATA_NAME + ".dat")
    if dat.main(["remove", os.path.join(s, "data", "in", DATA_NAME + ".dat"), out_dat] + DENIED_DATA):
        raise SystemExit("DATA_FAILED")

    files = sources(s)
    log(f"compile {len(files)} sources for {TARGET} (-j{a.jobs})")
    objs = compile_all(s, files, target_flags(clang, cxx, s), os.path.join(BUILD, "obj"), a.jobs)

    # Apple-only entry points: names from vectors/apple-only.json (see README).
    apple = json.load(open(os.path.join(VEC, "apple-only.json")))["symbols"]
    trap_s = os.path.join(BUILD, "traps.s")
    with open(trap_s, "w") as f:
        f.write(traps_asm(apple))
    trap_o = os.path.join(BUILD, "traps.o")
    run([clang, f"--target={TARGET}", "-c", trap_s, "-o", trap_o])
    objs.append(trap_o)

    defined, undefined = nm(nmtool, objs)
    capi = capi_names(s)
    # N01-3-2: ICU declares this CoreFoundation import U_DEPRECATED, not U_CAPI.
    capi.add("ubrk_safeClone")
    exports = sorted({"_" + n for n in capi} & defined | {"_" + n for n in apple})
    missing = sorted(n for n in capi if "_" + n not in defined)
    cxxsyms = sorted(x for x in undefined if CXX_RE.match(x))
    libsys = sorted(undefined - set(cxxsyms) - LINKER_MADE)
    ok = compare("exports.json", {"install_name": INSTALL_NAME, "count": len(exports),
                                  "apple_only_traps": len(apple),
                                  "declared_not_built": missing, "symbols": exports},
                 a.update_vectors)
    ok &= imports_within({LIBSYSTEM: libsys, LIBCXX: cxxsyms}, a.update_vectors)

    tbddir = os.path.join(BUILD, "tbd")
    os.makedirs(tbddir, exist_ok=True)
    with open(os.path.join(tbddir, "libSystem.B.tbd"), "w") as f:
        f.write(tbd(LIBSYSTEM, libsys, "1351"))
    with open(os.path.join(tbddir, "libc++.1.tbd"), "w") as f:
        f.write(tbd(LIBCXX, cxxsyms, "1800"))
    explist = os.path.join(BUILD, "exports.txt")
    with open(explist, "w") as f:
        f.write("\n".join(exports) + "\n")
    rsp = os.path.join(BUILD, "objs.rsp")
    with open(rsp, "w") as f:
        f.write("\n".join(objs) + "\n")
    lib = os.path.join(root, INSTALL_NAME.lstrip("/"))
    os.makedirs(os.path.dirname(lib), exist_ok=True)
    run([lld, "-dylib", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
         "-install_name", INSTALL_NAME, "-current_version", CURRENT_VERSION,
         "-compatibility_version", COMPAT_VERSION, "-exported_symbols_list", explist,
         "-dead_strip", "-adhoc_codesign",
         "-map", os.path.join(BUILD, "link.map"), "-o", lib, "@" + rsp,
         os.path.join(tbddir, "libSystem.B.tbd"), os.path.join(tbddir, "libc++.1.tbd")])
    log("linked", lib, os.path.getsize(lib), "bytes;", len(exports), "exports;",
        len(libsys), "libSystem +", len(cxxsyms), "libc++ imports")

    if a.host:
        host(s, clang, a.jobs)
    if a.negative_data:
        negative_data()
    return 0 if ok else 1


def host(s, clang, jobs):
    """Same sources for the Linux host (system libc/libstdc++), as a static archive."""
    hostdir = os.path.join(BUILD, "host")
    cxx = os.environ.get("TIROL_HOST_CXX") or shutil.which("c++") or shutil.which("g++")
    cc = os.environ.get("TIROL_HOST_CC") or shutil.which("cc") or shutil.which("gcc")

    def f(rel):
        comp, lang = (cxx, ["-std=c++17"]) if rel.endswith(".cpp") else (cc, ["-std=c11"])
        return ([comp, "-O1", "-fPIC", "-w"] + lang + [d for d in DEFINES if "TIMEZONE" not in d] +
                [part_define(rel), f"-I{s}/common", f"-I{s}/i18n"])
    files = sources(s)
    log(f"host compile {len(files)} sources")
    objs = compile_all(s, files, f, os.path.join(hostdir, "obj"), jobs)
    ar = os.path.join(hostdir, "libicucore-host.a")
    if os.path.exists(ar):
        os.remove(ar)
    run(["ar", "rcs", ar] + objs)
    log("host archive", ar)


if __name__ == "__main__":
    sys.exit(main())
