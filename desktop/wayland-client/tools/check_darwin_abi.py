"""Check the mini-ffi Darwin arm64 stack layout against the compiler.

    python3 tools/check_darwin_abi.py MINFFI_TEST

For every event in the protocols X02 uses (wayland, xdg-shell, tirol-window)
plus the mini-ffi test signatures, the listener call is (data, proxy, args...).
For each argument passed on the stack, clang -target arm64-apple-macos11 is
asked where that argument lives (a leaf function returning its address
compiles to `add x0, sp, #N`), and the offset must equal what
`MINFFI_TEST layout SIG` computes. Negative control: the same query for
aarch64-linux-gnu (AAPCS64, 8-byte slots) must disagree for at least one
signature, or the check could not tell the ABIs apart.
Uses $CLANG (default clang) and $CLANG_RESOURCE_DIR if set.
"""
import os
import re
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
XML = ["third_party/wayland/protocol/wayland.xml",
       "third_party/wayland-protocols/stable/xdg-shell/xdg-shell.xml",
       "protocol/tirol-window-v1.xml"]
CT = {"i": "int", "u": "unsigned", "p": "void *"}
LETTER = {"int": "i", "fixed": "i", "fd": "i", "uint": "u", "string": "p", "object": "p",
          "array": "p", "new_id": "p"}


def signatures():
    sigs = {"ppuiiiiiiup", "ppipiipuipiiupipiuupii"}
    for x in XML:
        for ev in ET.parse(os.path.join(HERE, x)).getroot().iter("event"):
            # client side: new_id in an event arrives as a proxy pointer
            sigs.add("pp" + "".join(LETTER[a.get("type")] for a in ev.iter("arg")))
    return sorted(s for s in sigs if len(s) > 8)


def clang_offsets(sig, target):
    src = []
    for k in range(8, len(sig)):
        params = ", ".join(f"{CT[c]} a{i}" for i, c in enumerate(sig))
        src.append(f"void *f{k}({params}) {{ return (void *)&a{k}; }}")
    cc = [os.environ.get("CLANG", "clang"), "-target", target, "-O1", "-S", "-o", "-",
          "-Wno-return-stack-address", "-ffreestanding", "-x", "c", "-"]
    if os.environ.get("CLANG_RESOURCE_DIR"):
        cc[1:1] = ["-resource-dir", os.environ["CLANG_RESOURCE_DIR"]]
    asm = subprocess.run(cc, input="\n".join(src), capture_output=True, text=True, check=True).stdout
    offs = []
    for k in range(8, len(sig)):
        body = re.search(rf"^_?f{k}:.*?(?:ret)", asm, re.S | re.M).group(0)
        m = re.search(r"add\s+x0,\s*sp,\s*#(\d+)", body)
        offs.append(int(m.group(1)) if m else (0 if re.search(r"mov\s+x0,\s*sp", body) else None))
    return offs


def main(argv=None):
    argv = argv or sys.argv[1:]
    fails, differs = 0, 0
    sigs = signatures()
    for sig in sigs:
        mine = [int(x) for x in subprocess.run([argv[0], "layout", sig], capture_output=True,
                                               text=True, check=True).stdout.split()]
        darwin = clang_offsets(sig, "arm64-apple-macos11")
        linux = clang_offsets(sig, "aarch64-linux-gnu")
        if mine != darwin:
            print(f"FAIL {sig}: mini-ffi {mine}, clang darwin {darwin}")
            fails += 1
        if linux != darwin:
            differs += 1
    if differs == 0:
        print("FAIL negative control: darwin and aarch64-linux layouts never differ")
        fails += 1
    print(f"{'ABI FAIL' if fails else 'ABI PASS'} ({len(sigs)} stack-spilling signatures, "
          f"{differs} differ from AAPCS64)")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
