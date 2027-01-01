#!/usr/bin/env python3
"""Build libsystem_malloc.dylib (Mach-O arm64) and inspect it.

Usage: dylib.py OUT
Checks: LC_ID_DYLIB install name; exports are exactly the functions and globals declared
in src/malloc.h (implemented or listed in src/unsupported.list); imports are exactly the
expected libsystem_kernel/libsystem_c symbols; each unsupported stub is
`movz x16,#id; brk #0x4c07`; no FP/SIMD register appears in the text. Prints one line
per check and a summary; exit 1 on any failure.
"""
import hashlib, os, re, subprocess, sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
INSTALL_NAME = "/usr/lib/system/libsystem_malloc.dylib"
IMPORTS = {"___error", "_getpid", "_mach_task_self_", "_mach_vm_allocate", "_mach_vm_deallocate",
           "_write", "_abort", "_getprogname"}
CFLAGS = ["--target=arm64-apple-macos14", "-ffreestanding", "-fno-builtin", "-nostdlib",
          "-mgeneral-regs-only", "-fno-stack-protector", "-O2", "-Wall", "-Wextra", "-Werror",
          "-I", os.path.join(HERE, "src")]


def run(cmd):
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode:
        sys.stderr.write(" ".join(cmd) + "\n" + r.stdout + r.stderr)
        sys.exit(1)
    return r.stdout


def header_symbols():
    text = open(os.path.join(HERE, "src/malloc.h")).read()
    text = re.sub(r"typedef[^;]*;", "", re.sub(r"typedef struct[^}]*}[^;]*;", "", text, flags=re.S), flags=re.S)
    funcs = set(re.findall(r"^[a-z_][\w ]*?\**\s*\b(\w+)\(", text, re.M))
    globs = set(re.findall(r"^extern [^(;]*?\**\s*\b(\w+);", text, re.M))
    return {"_" + s for s in funcs | globs}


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
    objs = []
    for c in ["scalable.c", "nano.c", "zone.c"]:
        o = os.path.join(out, c + ".o")
        run([os.environ.get("CC", "clang")] + CFLAGS + ["-c", os.path.join(HERE, "src", c), "-o", o])
        objs.append(o)
    o = os.path.join(out, "unsupported.S.o")
    run([os.environ.get("CC", "clang"), "--target=arm64-apple-macos14", "-c", os.path.join(out, "unsupported.S"), "-o", o])
    objs.append(o)
    want = header_symbols()
    with open(os.path.join(out, "exports.txt"), "w") as f:
        f.write("\n".join(sorted(want)) + "\n")
    lib = os.path.join(out, "libsystem_malloc.dylib")
    run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0", "-dylib",
         "-install_name", INSTALL_NAME, "-compatibility_version", "1.0.0", "-current_version", "1.0.0",
         "-exported_symbols_list", os.path.join(out, "exports.txt"),
         os.path.join(HERE, "tools/stubs/libsystem_kernel.tbd"),
         os.path.join(HERE, "tools/stubs/libsystem_c.tbd"), "-o", lib] + objs)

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
        m = re.search(re.escape(sym) + r":\n\s*[0-9a-f]*:?\s*mov\s+x16, #(0x[0-9a-f]+|\d+)\n\s*[0-9a-f]*:?\s*brk\s+#0x4c07", dis)
        if not m or int(m.group(1), 0) != ident:
            stubs_ok = False
            print(f"  stub {sym}: not movz x16,#{ident}; brk #0x4c07")
    check("unsupported_stubs", stubs_ok, f"{len(unsupported())} stubs")
    fp = re.findall(r"\s(?:v\d+|q\d+|d\d+|s\d+)[,.\s]", dis)
    check("general_regs_only", not fp, f"{len(fp)} FP/SIMD operands")
    print(f"dylib sha256 {hashlib.sha256(open(lib, 'rb').read()).hexdigest()} {os.path.getsize(lib)} bytes")
    sys.exit(0 if ok else 1)


main()
