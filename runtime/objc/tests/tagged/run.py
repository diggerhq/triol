#!/usr/bin/env python3
"""R01 tagged-pointer probe driver (original, Apache-2.0).

Reads objc_debug_tag60_permutations and objc_debug_taggedpointer_obfuscator
out of a libobjc.A.dylib, runs tests/tagged/probe.c (objc4's own inline
encoder, built for aarch64-linux, run under qemu-aarch64) with those values,
and compares the encodings with vectors/tagged.expected.

  run.py DYLIB                  positive: must match (exit 0)
  run.py DYLIB --swap 2,3       negative control: a copy of DYLIB with the
                                table's slots 2 and 3 swapped; must mismatch
"""
import argparse, glob, os, shutil, subprocess, sys, tempfile
HERE = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(HERE, "tools"))
from macho import MachO

def build_probe(out, clang):
    res = subprocess.run([clang, "-print-resource-dir"], check=True, text=True,
                         capture_output=True).stdout.strip()
    subprocess.run([clang, "--target=aarch64-linux-gnu", "-fuse-ld=lld", "-ffreestanding",
                    "-nostdlib", "-static", "-nostdinc", "-fno-stack-protector", "-O1",
                    "-isystem", os.path.join(HERE, "port", "include"),
                    "-isystem", os.path.join(res, "include"),
                    "-I", os.path.join(HERE, "build", "include"),
                    "-D__arm64__=1", "-D__APPLE__=1", "-Werror",
                    "-o", out, os.path.join(HERE, "tests", "tagged", "probe.c")], check=True)

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("dylib")
    ap.add_argument("--swap", help="negative control: swap these two table slots")
    ap.add_argument("--clang", default=os.environ.get("CLANG", "clang"))
    a = ap.parse_args()
    tmp = tempfile.mkdtemp(prefix="r01-tagged-")
    try:
        dylib = a.dylib
        m = MachO(dylib)
        tab = m.symbol("_objc_debug_tag60_permutations")
        if a.swap:
            i, j = (int(x) for x in a.swap.split(","))
            off = m.fileoff(tab, 8)
            m.data[off + i], m.data[off + j] = m.data[off + j], m.data[off + i]
            dylib = os.path.join(tmp, "libobjc.swapped.dylib")
            open(dylib, "wb").write(m.data)
            m = MachO(dylib)
        table = m.read(tab, 8)
        obf = int.from_bytes(m.read(m.symbol("_objc_debug_taggedpointer_obfuscator"), 8), "little")
        probe = os.path.join(tmp, "probe")
        build_probe(probe, a.clang)
        got = subprocess.run(["qemu-aarch64", probe, table.hex(), hex(obf)], check=True,
                             text=True, capture_output=True).stdout
        want = open(os.path.join(HERE, "vectors", "tagged.expected")).read()
        want = "".join(l + "\n" for l in want.splitlines() if l and not l.startswith("#"))
        print(f"table {table.hex()} obfuscator {obf:#x}")
        sys.stdout.write(got)
        if got == want:
            print("tagged: MATCH")
            return 0
        import difflib
        sys.stdout.writelines(difflib.unified_diff(want.splitlines(True), got.splitlines(True),
                                                   "vectors/tagged.expected", "probe"))
        print("tagged: MISMATCH")
        return 1
    finally:
        shutil.rmtree(tmp, ignore_errors=True)

if __name__ == "__main__":
    sys.exit(main())
