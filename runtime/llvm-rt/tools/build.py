#!/usr/bin/env python3
"""L08 build driver: LLVM runtimes for arm64-apple-macosx as Mach-O dylibs.

Fetches the pinned upstream tarballs (pins.json), checks their sha256, stages
them through I01 under OUT/third_party, compiles against Tirol's own Darwin headers (include/) and
links four dylibs at Apple's install names with ld64.lld. No SDK, no CMake.

  python3 -I tools/build.py --out build [--only NAME] [--cache DIR] [-j N]
"""
import argparse, concurrent.futures as cf, hashlib, json, os, shutil, subprocess, sys, tarfile, urllib.request

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TARGET = "arm64-apple-macosx14.0.0"
PLATFORM = ["-platform_version", "macos", "14.0", "14.0"]

# Install names, versions and dependency order. The current versions are
# Tirol's own numbers (no Mac read-out); compatibility 1.0.0 is what clients record.
LIBS = {
    "compiler_rt": {"install": "/usr/lib/system/libcompiler_rt.dylib", "deps": []},
    "unwind": {"install": "/usr/lib/system/libunwind.dylib", "deps": []},
    "cxxabi": {"install": "/usr/lib/libc++abi.dylib", "deps": []},
    "cxx": {"install": "/usr/lib/libc++.1.dylib", "deps": ["cxxabi"]},
}
ORDER = ["compiler_rt", "unwind", "cxxabi", "cxx"]
LIBSYSTEM = "/usr/lib/libSystem.B.dylib"


def sh(cmd, **kw):
    r = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, **kw)
    return r.returncode, r.stdout


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def fetch(out, cache):
    """Fetch the pinned monorepo tarball, check sha256, extract only pins.json's paths."""
    pins = json.load(open(os.path.join(HERE, "pins.json")))
    p = pins["tarball"]
    os.makedirs(cache, exist_ok=True)
    tb = os.path.join(cache, os.path.basename(p["url"]))
    if not os.path.exists(tb) or sha256(tb) != p["sha256"]:
        tmp = tb + ".part"
        urllib.request.urlretrieve(p["url"], tmp)
        os.replace(tmp, tb)
    got = sha256(tb)
    if got != p["sha256"]:
        sys.exit(f"FAIL fetch: sha256 {got} != pinned {p['sha256']}")
    # Extract into a fresh directory so the hash covers every staged input.
    import tempfile
    os.makedirs(out, exist_ok=True)
    src = tempfile.mkdtemp(prefix="extract-", dir=out)
    top = p["top"] + "/"
    with tarfile.open(tb) as t:
        for m in t:
            if not m.name.startswith(top):
                continue
            rel = m.name[len(top):]
            if any(rel == e or rel.startswith(e) for e in pins["extract"]):
                m.name = rel
                t.extract(m, src, filter="data")
    from import_llvm import stage
    try:
        return stage(out, src)
    finally:
        shutil.rmtree(src)


def resource_include():
    if os.environ.get("CLANG_RESOURCE_DIR"):
        return os.path.join(os.environ["CLANG_RESOURCE_DIR"], "include")
    rc, o = sh(["clang", "-print-resource-dir"])
    return os.path.join(o.strip(), "include")


def common_flags(src):
    return [
        "--target=" + TARGET, "-nostdinc", "-nostdinc++", "-fPIC", "-O2", "-g0", "-fno-ident", "-ffile-prefix-map=" + src + "=/llvm",
        "-Wno-unused-command-line-argument", "-Werror=implicit-function-declaration",
        "-mno-outline-atomics",
    ]


def sources(src):
    """Per library: list of (path, extra flags)."""
    crt = os.path.join(src, "compiler-rt", "lib", "builtins")
    unw = os.path.join(src, "libunwind")
    abi = os.path.join(src, "libcxxabi")
    cxx = os.path.join(src, "libcxx")
    cfg = os.path.join(HERE, "config")
    res = {}

    # compiler-rt builtins: GENERIC + aarch64 (CMakeLists.txt, APPLE branch). long
    # double is double on Darwin arm64, so the TF files compile to nothing but are kept.
    gen = open(os.path.join(HERE, "config", "builtins.txt")).read().split()
    res["compiler_rt"] = [(os.path.join(crt, f), ["-std=c++17" if f.endswith(".cpp") else "-std=c11",
                                                 "-fno-builtin", "-fvisibility=default", "-I", crt,
                                                 "-I", os.path.join(src, "third-party", "siphash", "include")])
                          for f in gen]

    uflags = ["-I", os.path.join(unw, "include"), "-D_LIBUNWIND_IS_NATIVE_ONLY",
              "-funwind-tables", "-fno-exceptions", "-fno-rtti",
              "-fstrict-aliasing"]
    res["unwind"] = []
    for f in ["libunwind.cpp", "Unwind-EHABI.cpp", "Unwind-seh.cpp", "UnwindLevel1.c",
              "UnwindLevel1-gcc-ext.c", "Unwind-sjlj.c", "Unwind-wasm.c", "UnwindRegistersRestore.S",
              "UnwindRegistersSave.S", "Unwind_AIXExtras.cpp"]:
        p = os.path.join(unw, "src", f)
        if f.endswith(".cpp"):
            fl = uflags + ["-std=c++17"]
        elif f.endswith(".c"):
            fl = uflags + ["-std=c99"]
        else:
            fl = uflags
        res["unwind"].append((p, fl))

    # __assertion_handler is generated from the vendor default, as libc++'s CMake does.
    gen = os.path.join(src, "..", "..", "tirol-gen")
    os.makedirs(gen, exist_ok=True)
    shutil.copyfile(os.path.join(cxx, "vendor", "llvm", "default_assertion_handler.in"),
                    os.path.join(gen, "__assertion_handler"))
    cxxinc = ["-isystem", os.path.join(cfg, "libcxx"), "-isystem", gen,
              "-isystem", os.path.join(cxx, "include")]
    aflags = cxxinc + ["-I", os.path.join(abi, "include"), "-I", os.path.join(cxx, "src"),
                       "-std=c++23", "-D_LIBCXXABI_BUILDING_LIBRARY", "-D_LIBCPP_BUILDING_LIBRARY",
                       "-DLIBCXXABI_USE_LLVM_UNWINDER=0", "-D_LIBCXXABI_FORGIVING_DYNAMIC_CAST",
                       "-fvisibility-inlines-hidden",
                       "-D_LIBCPP_DISABLE_EXTERN_TEMPLATE", "-funwind-tables", "-fstrict-aliasing",
                       "-fsized-deallocation"]
    res["cxxabi"] = [(os.path.join(abi, "src", f), aflags) for f in
                     ["cxa_aux_runtime.cpp", "cxa_default_handlers.cpp", "cxa_demangle.cpp",
                      "cxa_exception_storage.cpp", "cxa_guard.cpp", "cxa_handlers.cpp",
                      "cxa_vector.cpp", "cxa_virtual.cpp", "stdlib_exception.cpp",
                      "stdlib_stdexcept.cpp", "stdlib_typeinfo.cpp", "abort_message.cpp",
                      "fallback_malloc.cpp", "private_typeinfo.cpp", "cxa_exception.cpp",
                      "cxa_personality.cpp", "stdlib_new_delete.cpp"]]  # no cxa_thread_atexit.cpp on APPLE

    xflags = cxxinc + ["-I", os.path.join(cxx, "src"), "-I", os.path.join(abi, "include"),
                       "-std=c++23", "-D_LIBCPP_BUILDING_LIBRARY", "-DLIBCXX_BUILDING_LIBCXXABI",
                       "-DLIBCXX_BUILDING_LIBCXXABI", "-D_LIBCPP_REMOVE_TRANSITIVE_INCLUDES",
                       "-fvisibility-inlines-hidden", "-fvisibility=hidden", "-faligned-allocation",
                       "-fsized-deallocation", "-fstrict-aliasing", "-Wno-user-defined-literals", "-Wno-reserved-module-identifier",
                       "-I", os.path.join(src, "libc"), "-DLIBC_NAMESPACE=__llvm_libc_common_utils"]
    xs = open(os.path.join(HERE, "config", "libcxx-sources.txt")).read().split()
    res["cxx"] = [(os.path.join(cxx, "src", f), xflags) for f in xs]
    return res


def obj_path(out, lib, path, src):
    rel = os.path.relpath(path, src).replace("/", "__")
    return os.path.join(out, "obj", lib, rel + ".o")


def compile_one(args):
    path, flags, obj, common = args
    os.makedirs(os.path.dirname(obj), exist_ok=True)
    # Per-library include paths (libc++ headers) must precede the C headers.
    cmd = ["clang"] + common + flags + ["-isystem", os.path.join(HERE, "include"),
                                        "-isystem", resource_include(), "-c", path, "-o", obj]
    if path.endswith((".cpp",)):
        cmd[0] = "clang++"
    rc, o = sh(cmd)
    return path, rc, o


def build_lib(out, src, lib, srcs, jobs, keep_going):
    common = common_flags(src)
    work = [(p, fl, obj_path(out, lib, p, src), common) for p, fl in srcs]
    fails = []
    with cf.ThreadPoolExecutor(jobs) as ex:
        for path, rc, o in ex.map(compile_one, work):
            if rc:
                fails.append((path, o))
    for path, o in fails[:int(os.environ.get('L08_SHOW', '8'))]:
        print(f"--- compile {lib}: {os.path.relpath(path, src)}\n{o[:4000]}")
    if fails:
        print(f"FAIL compile {lib}: {len(fails)} of {len(work)} units")
        if not keep_going:
            sys.exit(1)
        return None
    return [w[2] for w in work]


def link(out, lib, objs):
    meta = LIBS[lib]
    dylib = os.path.join(out, "lib", os.path.basename(meta["install"]))
    os.makedirs(os.path.dirname(dylib), exist_ok=True)
    cmd = ["ld64.lld", "-arch", "arm64"] + PLATFORM + [
        "-dylib", "-install_name", meta["install"], "-compatibility_version", "1.0.0",
        "-current_version", "1.0.0", "-fixup_chains", "-no_uuid", "-no_adhoc_codesign", "-o", dylib,
        os.path.join(out, "tbd", "libSystem.B.tbd")]
    for d in meta["deps"]:
        # Apple's libc++ re-exports libc++abi's public symbols. ld64.lld has no
        # -reexported_symbols_list, so the whole dylib is re-exported (LC_REEXPORT_DYLIB).
        cmd += ["-reexport_library", os.path.join(out, "lib", os.path.basename(LIBS[d]["install"]))]
    exp = os.path.join(HERE, "config", f"{lib}.link")
    if os.path.exists(exp):
        for line in open(exp).read().split("\n"):
            line = line.strip()
            if line and not line.startswith("#"):
                cmd += [a.replace("@SRC@", os.path.join(out, "third_party", "llvm-runtimes")).replace("@HERE@", HERE)
                        for a in line.split()]
    cmd += objs
    rc, o = sh(cmd)
    if rc:
        print(o[:6000])
        sys.exit(f"FAIL link {lib}")
    return dylib


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--cache")
    ap.add_argument("--only", choices=ORDER)
    ap.add_argument("-j", type=int, default=os.cpu_count() or 4)
    ap.add_argument("--keep-going", action="store_true")
    ap.add_argument("--no-link", action="store_true")
    a = ap.parse_args()
    out = os.path.abspath(a.out)
    sys.path.insert(0, os.path.join(HERE, "tools"))
    src = fetch(out, a.cache or os.path.join(out, "cache"))
    import gen_tbd
    gen_tbd.write(os.path.join(HERE, "config", "libsystem-imports.txt"), os.path.join(out, "tbd", "libSystem.B.tbd"),
                  LIBSYSTEM)
    allsrc = sources(src)
    failed = False
    for lib in ORDER:
        if a.only and lib != a.only:
            continue
        objs = build_lib(out, src, lib, allsrc[lib], a.j, a.keep_going)
        failed |= objs is None
        if objs and not a.no_link:
            d = link(out, lib, objs)
            print(f"built {lib}: {d} {sha256(d)}")
    if failed:
        sys.exit(1)

if __name__ == "__main__":
    main()
