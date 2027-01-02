#!/usr/bin/env python3
"""Build libsystem_blocks.dylib (Mach-O arm64) and inspect it.

Usage: dylib.py OUT
Checks: LC_ID_DYLIB install name; exports are exactly EXPORTS (implemented entry points,
the six _NSConcrete* isa arrays, and the src/unsupported.list stubs); imports are exactly
_malloc and _free; each unsupported stub is `movz x16,#id; brk #0x4c09`; no FP/SIMD
register in the text; and the tests compiled for arm64-apple-macos import only Blocks
symbols this dylib exports (what clang -fblocks emits for a Mac-built program).
Prints one line per check and a summary; exit 1 on any failure.
"""
import hashlib, os, re, subprocess, sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
INSTALL_NAME = "/usr/lib/system/libsystem_blocks.dylib"
IMPORTS = {"_malloc", "_free"}
IMPLEMENTED = {
    "__Block_copy", "__Block_release", "__Block_object_assign", "__Block_object_dispose",
    "__Block_use_RR2", "_Block_size", "__Block_has_signature", "__Block_signature",
    "__Block_use_stret", "__Block_layout", "__Block_extended_layout", "__Block_tryRetain",
    "__Block_isDeallocating",
    "__NSConcreteStackBlock", "__NSConcreteMallocBlock", "__NSConcreteAutoBlock",
    "__NSConcreteFinalizingBlock", "__NSConcreteGlobalBlock", "__NSConcreteWeakBlockVariable",
}
CC = os.environ.get("CC", "clang")
CFLAGS = ["--target=arm64-apple-macos14", "-ffreestanding", "-fno-builtin", "-nostdlib",
          "-mgeneral-regs-only", "-fno-stack-protector", "-O2", "-Wall", "-Wextra", "-Werror",
          "-I", os.path.join(HERE, "src")]


def run(cmd):
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode:
        sys.stderr.write(" ".join(cmd) + "\n" + r.stdout + r.stderr)
        sys.exit(1)
    return r.stdout


def unsupported():
    rows = {}
    for line in open(os.path.join(HERE, "src/unsupported.list")):
        f = line.split("#", 1)[0].split()
        if f:
            rows["_" + f[1]] = int(f[0])
    return rows


def main():
    out = os.path.abspath(sys.argv[1])
    os.makedirs(out, exist_ok=True)
    run([sys.executable, "-I", os.path.join(HERE, "tools/gen_unsupported.py"),
         os.path.join(HERE, "src/unsupported.list"), os.path.join(out, "unsupported.S"), "--macho"])
    objs = [os.path.join(out, "runtime.o"), os.path.join(out, "unsupported.o")]
    run([CC] + CFLAGS + ["-c", os.path.join(HERE, "src/runtime.c"), "-o", objs[0]])
    run([CC, "--target=arm64-apple-macos14", "-c", os.path.join(out, "unsupported.S"), "-o", objs[1]])
    want = IMPLEMENTED | set(unsupported())
    with open(os.path.join(out, "exports.txt"), "w") as f:
        f.write("\n".join(sorted(want)) + "\n")
    lib = os.path.join(out, "libsystem_blocks.dylib")
    run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0", "-dylib",
         "-install_name", INSTALL_NAME, "-compatibility_version", "1.0.0", "-current_version", "1.0.0",
         "-exported_symbols_list", os.path.join(out, "exports.txt"),
         os.path.join(HERE, "tools/stubs/libsystem_malloc.tbd"), "-o", lib] + objs)

    ok = True
    def check(name, cond, detail=""):
        nonlocal ok
        ok &= bool(cond)
        print(f"dylib {name}: {'ok' if cond else 'FAIL'}{(' ' + detail) if detail else ''}")

    hdr = run(["llvm-objdump", "--macho", "--private-headers", lib])
    check("install_name", re.search(r"cmd LC_ID_DYLIB\n.*\n\s+name " + re.escape(INSTALL_NAME) + r" ", hdr))
    exports = set(re.findall(r"^0x[0-9A-Fa-f]+\s+(\S+)$",
                             run(["llvm-objdump", "--macho", "--exports-trie", lib]), re.M))
    check("exports", exports == want, f"{len(exports)} symbols"
          + (f"; missing {sorted(want - exports)} extra {sorted(exports - want)}" if exports != want else ""))
    nm = run(["llvm-nm", "-u", lib]).split()
    check("imports", set(nm) == IMPORTS, " ".join(sorted(nm)))
    dis = run(["llvm-objdump", "--macho", "-d", "--no-show-raw-insn", lib])
    stubs_ok = True
    for sym, ident in unsupported().items():
        m = re.search(re.escape(sym) + r":\n\s*[0-9a-f]*:?\s*mov\s+x16, #(0x[0-9a-f]+|\d+)\n\s*[0-9a-f]*:?\s*brk\s+#0x4c09", dis)
        if not m or int(m.group(1), 0) != ident:
            stubs_ok = False
            print(f"  stub {sym}: not movz x16,#{ident}; brk #0x4c09")
    check("unsupported_stubs", stubs_ok, f"{len(unsupported())} stubs")
    fp = re.findall(r"\s(?:v\d+|q\d+|d\d+|s\d+)[,.\s]", dis)
    check("general_regs_only", not fp, f"{len(fp)} FP/SIMD operands")

    # What a Mac-built -fblocks program needs from this dylib.
    need = set()
    for t in ["blocks.c", "objects.c"]:
        o = os.path.join(out, "mac-" + t + ".o")
        run([CC, "--target=arm64-apple-macos14", "-fblocks", "-O2", "-Wall", "-Werror", "-DL09_GUEST",
             "-I", os.path.join(HERE, "src"), "-I", os.path.join(HERE, "harness"),
             "-I", os.path.join(HERE, "tests"), "-c", os.path.join(HERE, "tests", t), "-o", o])
        need |= {s for s in run(["llvm-nm", "-u", o]).split() if re.match(r"_+(Block|NSConcrete)", s)}
    check("mac_test_imports", need <= exports, " ".join(sorted(need))
          + (f"; missing {sorted(need - exports)}" if not need <= exports else ""))
    print(f"dylib sha256 {hashlib.sha256(open(lib, 'rb').read()).hexdigest()} {os.path.getsize(lib)} bytes")
    sys.exit(0 if ok else 1)


main()
