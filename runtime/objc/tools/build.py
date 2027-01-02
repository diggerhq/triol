#!/usr/bin/env python3
"""R01 build: compile objc4-951.7 (upstream/, byte-identical I01 import) plus the
Tirol port (port/) into build/libobjc.A.dylib for arm64-apple-macos14, with no
SDK, then write build/imports.json: every undefined symbol of the dylib routed
to the Tirol component that must provide it.

Flags follow objc4's own project (objc.xcodeproj, release config): gnu++20,
no C++ exceptions or RTTI, hidden symbols, OS_OBJECT_USE_OBJC=0, NDEBUG=1,
-momit-leaf-frame-pointer, __DATA,__objc_data aligned to 0x1000, exports
limited by upstream/unexported_symbols.

objc4's runtime/llvm-*.h are NCSA-licensed, which the A11 allowlist does not
yet admit; they are fetched here at the pinned revision into build/ (never
committed) and checked against the sha256 values below.
"""
import argparse, glob, hashlib, json, os, re, shutil, subprocess, sys, urllib.request
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
UP = os.path.join(HERE, "upstream")
PORT = os.path.join(HERE, "port")
REV = "ebfe77e64331034c867285a95d3ac205203291d5"
NCSA = {
    "llvm-AlignOf.h": "72ce4f4732ced2db6d12f9b8d4bea74cf31a13c0cab342991d2b6175894917c3",
    "llvm-DenseMap.h": "499f5987783a22d66d8e52ac156eaa270fb0cb1eb1cd1835212797d6fa8097c8",
    "llvm-DenseMapInfo.h": "a267c3f4f7f789d3eed5b38fb64b02c3a1468b088a4c5af7f835a880806235f0",
    "llvm-DenseSet.h": "ddcb056200df1582b0c2176e74fa408d542b08437c3ccb9bd2b2372d32424680",
    "llvm-MathExtras.h": "6ef22ef8b2b51922fb6e6cdc48991f4e2bcdd2cb48f157c52bb07cb1c08e1d6e",
    "llvm-type_traits.h": "cafd65597b65226e1eed1c721ae80c2be5181381d37f7be67cc0eeba2e6a5634",
}
# The 33 objc4 translation units objc4's libobjc target builds for arm64 macOS.
SOURCES = """NSObject.mm Object.mm Protocol.mm hashtable2.mm maptable.mm objc-accessors.mm
objc-auto.mm objc-block-trampolines.mm objc-blocktramps-arm64.s objc-cache.mm objc-class.mm
objc-errors.mm objc-exception.mm objc-file.mm objc-initialize.mm objc-layout.mm objc-load.mm
objc-loadmethod.mm objc-lockdebug.mm objc-magicsel.m objc-opt.mm objc-os.mm objc-references.mm
objc-runtime-new.mm objc-runtime.mm objc-sel-table.s objc-sel.mm objc-sync.mm
objc-typeencoding.mm objc-weak.mm objc-zalloc.mm retain-release-helpers-arm64.s
Messengers.subproj/objc-msg-arm64.s""".split()
PORT_SOURCES = ["dyld_glue.c", "lock.c", "platform.c", "trampolines.c", "unsupported.c"]
# objc4 sources built through an original port/src wrapper that includes them
# unchanged after port adjustments (see each wrapper header).
WRAPPED = {"objc-block-trampolines.mm": "block_trampolines.mm",
           "objc-runtime-new.mm": "image_exports.mm",
           "retain-release-helpers-arm64.s": "retain_release_helpers.S"}

# Owner of each import, by exact name or prefix (first match wins).
OWNERS = [
    ("L02 runtime/dyld", r"^_(dl(open|sym|close|error|addr)|_dyld_get_prog_image_header|dyld_image_(header|path)_containing_address|_dyld_objc_notify_register|_NSGetExecutablePath)$"),
    ("L06 runtime/libpthread", r"^_(pthread_\w+|os_unfair_lock_(lock|trylock|unlock))$"),
    ("L09 runtime/blocks", r"^(__Block_\w+|__NSConcrete\w+Block)$"),
    ("L07 malloc", r"^_(malloc\w*|calloc|free|realloc|reallocf|posix_memalign)$"),
    ("libc++abi/libunwind", r"^(___cxa_\w+|___gxx_personality_v0|__Unwind_\w+|_unw_\w+|__ZSt9terminatev|__ZSt13set_terminate\w+|__ZdlPv\w*|__ZdaPv\w*|__Znwm|__Znam|___libcpp_verbose_abort|__ZNSt3__1\w+)$"),
    ("swift runtime (none on Tirol)", r"^_swift_\w+$"),
    ("K mach (kernel/mach, K02)", r"^_(mach_\w+|vm_\w+|task_\w+|thread_get_state)$"),
    ("C04/L04 libSystem libc", r"^_{1,3}\w+$"),
]

def sh(cmd, **kw):
    return subprocess.run(cmd, check=True, text=True, capture_output=True, **kw).stdout

def find_libcxx(arg):
    cands = [arg, os.environ.get("LIBCXX")]
    cands += sorted(glob.glob("/usr/lib/llvm-*/include/c++/v1"), reverse=True)
    cands += sorted(glob.glob("/nix/store/*-libcxx-*-dev/include/c++/v1"), reverse=True)
    for c in cands:
        if c and os.path.isfile(os.path.join(c, "__config")):
            return c
    sys.exit("build.py: no libc++ headers (install libc++-19-dev or pass --libcxx)")

def fetch_ncsa(dest, cache):
    os.makedirs(dest, exist_ok=True)
    for name, want in NCSA.items():
        path = os.path.join(dest, name)
        data = None
        if cache and os.path.isfile(os.path.join(cache, name)):
            data = open(os.path.join(cache, name), "rb").read()
        elif os.path.isfile(path):
            data = open(path, "rb").read()
        if data is None or hashlib.sha256(data).hexdigest() != want:
            url = f"https://raw.githubusercontent.com/apple-oss-distributions/objc4/{REV}/runtime/{name}"
            data = urllib.request.urlopen(url, timeout=60).read()
        got = hashlib.sha256(data).hexdigest()
        if got != want:
            sys.exit(f"build.py: {name} sha256 {got} != pinned {want}")
        open(path, "wb").write(data)

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(HERE, "build"))
    ap.add_argument("--libcxx")
    ap.add_argument("--ncsa-cache", help="directory holding the llvm-*.h files (else fetched)")
    ap.add_argument("--clang", default=os.environ.get("CLANG", "clang"))
    ap.add_argument("--resource-dir", help="clang resource directory (default: clang -print-resource-dir)")
    ap.add_argument("--ld", default=os.environ.get("LD64", "ld64.lld"))
    ap.add_argument("-D", action="append", default=[], help="extra define (negative controls)")
    a = ap.parse_args()
    out = os.path.abspath(a.out)
    libcxx = find_libcxx(a.libcxx)
    major = int(re.search(r"define _LIBCPP_VERSION (\d+)", open(os.path.join(libcxx, "__config")).read()).group(1)) // 10000
    inc = os.path.join(out, "include", "objc")
    shutil.rmtree(os.path.join(out, "include"), ignore_errors=True)
    os.makedirs(inc)
    for h in glob.glob(os.path.join(UP, "runtime", "*.h")):
        shutil.copy(h, inc)
    adt = os.path.join(out, "adt")
    fetch_ncsa(adt, a.ncsa_cache)
    objdir = os.path.join(out, "obj")
    os.makedirs(objdir, exist_ok=True)
    resdir = a.resource_dir or sh([a.clang, "-print-resource-dir"]).strip()
    common = [a.clang, "-target", "arm64-apple-macos14.0", "-nostdinc",
              "-isystem", os.path.join(PORT, "libcxx"), "-isystem", libcxx,
              "-isystem", os.path.join(PORT, "include"), "-DTIROL_LIBCXX_MAJOR=%d" % major,
              "-isystem", os.path.join(HERE, "tests", "stubs", "blocks", "include"),
              "-isystem", os.path.join(resdir, "include"),
              "-I", os.path.join(out, "include"), "-I", os.path.join(UP, "runtime"), "-I", adt,
              "-fobjc-runtime=macosx-14.0", "-fno-objc-convert-messages-to-runtime-calls",
              "-fdollars-in-identifiers", "-fvisibility=hidden", "-fno-exceptions", "-fno-rtti",
              "-fobjc-arc-exceptions", "-fblocks", "-momit-leaf-frame-pointer",
              "-D_LIBCPP_VISIBLE=", "-DOS_OBJECT_USE_OBJC=0", "-DNDEBUG=1", "-O2",
              "-ffile-prefix-map=" + HERE + "=.", "-w"] + ["-D" + d for d in a.D]
    jobs = []
    for s in SOURCES:
        src = os.path.join(PORT, "src", WRAPPED[s]) if s in WRAPPED else os.path.join(UP, "runtime", s)
        ext = os.path.splitext(s)[1]
        lang = {".mm": ["-x", "objective-c++", "-std=gnu++20", "-nostdinc++"],
                ".m": ["-x", "objective-c", "-std=gnu17"], ".s": ["-x", "assembler-with-cpp"]}[ext]
        # Object lacks an explicit visibility attribute. Keep its isa offset
        # private at link time while exposing both class records.
        if s == "Object.mm":
            lang.append("-fvisibility=default")
        jobs.append((common + lang, src, os.path.join(objdir, os.path.basename(s) + ".o")))
    for s in PORT_SOURCES:
        jobs.append((common + ["-x", "c", "-std=gnu17", "-Wall", "-Werror", "-Wno-unused-function"],
                     os.path.join(PORT, "src", s), os.path.join(objdir, "port-" + s + ".o")))

    def compile_one(j):
        flags, src, obj = j
        r = subprocess.run(flags + ["-c", src, "-o", obj], text=True, capture_output=True)
        return src, r.returncode, r.stderr
    with ThreadPoolExecutor(os.cpu_count() or 2) as ex:
        results = list(ex.map(compile_one, jobs))
    bad = [(s, e) for s, rc, e in results if rc]
    for s, e in bad:
        sys.stderr.write(f"FAIL compile {os.path.relpath(s, HERE)}\n{e}\n")
    if bad:
        sys.exit(1)
    dylib = os.path.join(out, "libobjc.A.dylib")
    sh([a.ld, "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0", "-dylib",
        "-install_name", "/usr/lib/libobjc.A.dylib", "-current_version", "228.0.0",
        "-compatibility_version", "1.0.0", "-o", dylib,
        "-sectalign", "__DATA", "__objc_data", "0x1000",
        "-unexported_symbol", "_OBJC_IVAR_$_Object.isa",
        "-unexported_symbols_list", os.path.join(UP, "unexported_symbols"),
        "-undefined", "dynamic_lookup", "-no_uuid"] + [j[2] for j in jobs])
    write_imports(dylib, os.path.join(out, "imports.json"))
    print(f"built {os.path.relpath(dylib)} ({os.path.getsize(dylib)} bytes, "
          f"{len(SOURCES)} objc4 + {len(PORT_SOURCES)} port sources)")

def nm(dylib, flag):
    tool = shutil.which("llvm-nm") or "nm"
    return [l.split()[-1] for l in sh([tool, flag, dylib]).splitlines() if l.strip()]

def write_imports(dylib, path):
    undef = sorted(set(nm(dylib, "-u")))
    routed = {}
    for s in undef:
        owner = next(o for o, rx in OWNERS if re.match(rx, s))
        routed.setdefault(owner, []).append(s)
    exports = sorted(set(nm(dylib, "-gU")))
    json.dump({"dylib": "libobjc.A.dylib", "imports": len(undef), "exports": len(exports),
               "by_owner": routed}, open(path, "w"), indent=1, sort_keys=True)
    open(os.path.join(os.path.dirname(path), "exports.txt"), "w").write("\n".join(exports) + "\n")

if __name__ == "__main__":
    main()
