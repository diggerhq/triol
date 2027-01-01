#!/usr/bin/env python3
"""Compare built dylibs with facts from the pinned LLVM tree and Apple's public layout.

Checks (each failure is printed; exit 1 if any):
  - install names, LC_LOAD/REEXPORT dylibs, no LC_RPATH, platform macOS 14.0, arm64
  - libc++ own exports == abilist entries of type FUNC/OBJECT (upstream's Apple arm64 list)
  - abilist type 'I' (re-exported) symbols: exported by libc++abi
  - libc++abi exports == union of its .exp lists
  - libunwind exports the _Unwind_* / unw_* API and __unw_* aliases; compiler_rt exports
    the builtins it was built from
  - every image carries __unwind_info (compact unwind)
Run: check_abi.py <lib dir> <pinned src dir>
"""
import ast, os, re, subprocess, sys

fails = []


def fail(msg):
    fails.append(msg)
    print("FAIL", msg)


def run(*a):
    return subprocess.run(a, capture_output=True, text=True, check=True).stdout


def exports(path):
    out, re_ = set(), set()
    for l in run("llvm-objdump", "--macho", "--exports-trie", path).splitlines():
        p = l.split()
        if len(p) >= 2 and p[0].startswith("0x"):
            out.add(p[1])
        elif len(p) >= 2 and p[0] == "[re-export]":
            re_.add(p[1])
    return out, re_


def load_cmds(path):
    txt = run("llvm-objdump", "--macho", "--private-headers", path)
    cmds = []
    cur = None
    for l in txt.splitlines():
        l = l.strip()
        m = re.match(r"cmd (\S+)", l)
        if m:
            cur = {"cmd": m.group(1)}
            cmds.append(cur)
        elif cur is not None:
            m = re.match(r"(name|platform|minos|sdk) (\S+)", l)
            if m:
                cur[m.group(1)] = m.group(2)
    hdr = txt.split("Load command")[0]
    return hdr, cmds


EXPECT = {
    "libc++.1.dylib": ("/usr/lib/libc++.1.dylib",
                       [("LC_LOAD_DYLIB", "/usr/lib/libSystem.B.dylib"),
                        # ld64.lld emits a load ordinal as well as the re-export.
                        ("LC_LOAD_DYLIB", "/usr/lib/libc++abi.dylib"),
                        ("LC_REEXPORT_DYLIB", "/usr/lib/libc++abi.dylib")]),
    "libc++abi.dylib": ("/usr/lib/libc++abi.dylib", [("LC_LOAD_DYLIB", "/usr/lib/libSystem.B.dylib")]),
    "libunwind.dylib": ("/usr/lib/system/libunwind.dylib", [("LC_LOAD_DYLIB", "/usr/lib/libSystem.B.dylib")]),
    "libcompiler_rt.dylib": ("/usr/lib/system/libcompiler_rt.dylib",
                             [("LC_LOAD_DYLIB", "/usr/lib/libSystem.B.dylib")]),
}


def main():
    lib, src = sys.argv[1], sys.argv[2]
    for name, (inst, deps) in EXPECT.items():
        p = os.path.join(lib, name)
        before = len(fails)
        hdr, cmds = load_cmds(p)
        if "ARM64" not in hdr or "DYLIB" not in hdr:
            fail(f"{name}: header is not an arm64 MH_DYLIB")
        ids = [c.get("name") for c in cmds if c["cmd"] == "LC_ID_DYLIB"]
        if ids != [inst]:
            fail(f"{name}: LC_ID_DYLIB {ids} != {inst}")
        got = [(c["cmd"], c.get("name")) for c in cmds
               if c["cmd"] in ("LC_LOAD_DYLIB", "LC_REEXPORT_DYLIB", "LC_LOAD_WEAK_DYLIB")]
        if sorted(got) != sorted(deps):
            fail(f"{name}: dylib deps {got} != {deps}")
        if any(c["cmd"] == "LC_RPATH" for c in cmds):
            fail(f"{name}: has LC_RPATH")
        bv = [c for c in cmds if c["cmd"] == "LC_BUILD_VERSION"]
        if len(bv) != 1 or bv[0].get("platform", "").lower() != "macos" or bv[0].get("minos") != "14.0":
            fail(f"{name}: build version {bv}")
        secs = run("llvm-objdump", "--macho", "--section-headers", p)
        if "__unwind_info" not in secs:
            fail(f"{name}: no __unwind_info")
        if len(fails) == before:
            print(f"ok   {name}: {inst}, deps {[d[1] for d in deps]}")

    ab = [ast.literal_eval(l) for l in
          open(os.path.join(src, "libcxx/lib/abi/arm64-apple-darwin.libcxxabi.v1.stable.exceptions.nonew.abilist"))]
    own = {a["name"] for a in ab if a["is_defined"] and a["type"] != "I"}
    indirect = {a["name"] for a in ab if a["type"] == "I"}
    cxx, _ = exports(os.path.join(lib, "libc++.1.dylib"))
    abi, _ = exports(os.path.join(lib, "libc++abi.dylib"))
    miss, extra = sorted(own - cxx), sorted(cxx - own)
    if miss:
        fail(f"libc++ lacks {len(miss)} abilist exports: {miss[:10]}")
    if extra:
        fail(f"libc++ has {len(extra)} exports not in the abilist: {extra[:10]}")
    print(f"{'ok  ' if not (miss or extra) else 'FAIL'} libc++ exports {len(cxx)} vs abilist {len(own)}")
    miss = sorted(indirect - abi)
    if miss:
        fail(f"libc++abi lacks {len(miss)} symbols libc++ re-exports: {miss[:10]}")
    explist = set()
    for f in ["symbols-not-reexported", "cxxabiv1", "fundamental-types", "itanium-base", "std-misc",
              "new-delete", "std-exceptions", "itanium-exceptions", "personality-v0"]:
        for l in open(os.path.join(src, "libcxxabi/lib", f + ".exp")):
            l = l.strip()
            if l and not l.startswith("#"):
                explist.add(l)
    if abi != explist:
        fail(f"libc++abi exports differ from .exp lists: -{sorted(explist - abi)[:10]} +{sorted(abi - explist)[:10]}")
    print(f"{'ok  ' if abi == explist else 'FAIL'} libc++abi exports {len(abi)} (re-exported by libc++: {len(indirect)})")

    symbols = run("llvm-nm", os.path.join(lib, "libunwind.dylib"))
    for method in ("getInfoFromDwarfSection", "stepWithCompactEncoding"):
        if method not in symbols:
            fail(f"libunwind lacks {method}")
    unw, _ = exports(os.path.join(lib, "libunwind.dylib"))
    api = ["__Unwind_RaiseException", "__Unwind_Resume", "__Unwind_DeleteException", "__Unwind_GetIP",
           "__Unwind_SetIP", "__Unwind_GetGR", "__Unwind_SetGR", "__Unwind_GetLanguageSpecificData",
           "__Unwind_GetRegionStart", "__Unwind_Backtrace", "__Unwind_FindEnclosingFunction",
           "__Unwind_GetCFA", "__Unwind_ForcedUnwind", "__Unwind_Resume_or_Rethrow",
           "___register_frame", "___deregister_frame", "__Unwind_Find_FDE",
           "_unw_getcontext", "_unw_init_local", "_unw_step", "_unw_get_reg", "_unw_set_reg",
           "_unw_get_proc_info", "_unw_get_proc_name", "_unw_resume",
           ]  # __unw_* stay hidden: upstream default (LIBUNWIND_HIDE_SYMBOLS off) exports the unw_* aliases
    miss = [s for s in api if s not in unw]
    if miss:
        fail(f"libunwind lacks {miss}")
    print(f"{'ok  ' if not miss else 'FAIL'} libunwind exports {len(unw)}")
    crt, _ = exports(os.path.join(lib, "libcompiler_rt.dylib"))
    api = ["___divti3", "___udivti3", "___modti3", "___umodti3", "___muloti4", "___floattidf",
           "___fixdfti", "___clzti2", "___popcountdi2", "___isOSVersionAtLeast", "___isPlatformVersionAtLeast",
           "___gcc_personality_v0", "___emutls_get_address", "___extendhfsf2", "___truncsfhf2",
           "___clear_cache", "___enable_execute_stack"]
    miss = [s for s in api if s not in crt]
    if miss:
        fail(f"compiler_rt lacks {miss}")
    print(f"{'ok  ' if not miss else 'FAIL'} compiler_rt exports {len(crt)}")
    sys.exit(1 if fails else 0)


if __name__ == "__main__":
    main()
