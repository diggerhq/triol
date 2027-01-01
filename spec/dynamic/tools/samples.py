#!/usr/bin/env python3
"""Generate the minimal Mach-O samples in vectors/samples.json and run them through A12 tplan.

Usage: samples.py [--keep DIR]. Bytes are written to a temp dir, never committed.
Each negative sample has a positive control built the same way without the defect; both must behave.
"""
import json
import os
import struct
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402

LIB = "/usr/lib/libSystem.B.dylib"
MAIN = "/usr/bin/sample"
NAMES = ["___stdoutp", "_fwrite", "_malloc"]
LC_LOAD_DYLIB = 0xC
LC_REEXPORT_DYLIB = 0x8000001F
S_THREAD_LOCAL_VARIABLES = 0x13


def exe(g):
    binds = [("got", i, 1, n, False, 0) for i, n in enumerate(NAMES)]
    return g.image(kind="exe", deps=[(LC_LOAD_DYLIB, LIB)], exports=g.EXE_EXPORTS, binds=binds, chained=True)


def set_section_type(data, sectname, ty):
    b = bytearray(data)
    ncmds = struct.unpack_from("<I", b, 16)[0]
    p, hit = 32, 0
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", b, p)
        if cmd == c.LC_SEGMENT_64:
            for i in range(struct.unpack_from("<I", b, p + 64)[0]):
                s = p + 72 + 80 * i
                if b[s:s + 16].rstrip(b"\0") == sectname:
                    fl = struct.unpack_from("<I", b, s + 64)[0]
                    struct.pack_into("<I", b, s + 64, (fl & ~0xFF) | ty)
                    hit += 1
        p += size
    assert hit == 1, sectname
    return bytes(b)


def builds():
    """name -> (negative store, positive control store)."""
    g = c.gen()
    e = exe(g)
    lib = c.flat_provider(LIB, NAMES)
    flag = bytearray(e)
    struct.pack_into("<I", flag, 24, struct.unpack_from("<I", flag, 24)[0] | c.MH_HAS_TLV_DESCRIPTORS)
    good = {MAIN: e, LIB: lib}
    return {
        "exe_flag_tlv": ({MAIN: bytes(flag), LIB: lib}, good),
        "exe_section_tlv": ({MAIN: set_section_type(e, b"__data", S_THREAD_LOCAL_VARIABLES), LIB: lib}, good),
        "exe_without_provider": ({MAIN: e}, good),
        "provider_reexports": ({MAIN: e, LIB: g.image(kind="lib", install=LIB, chained=True,
                                                     exports={n: (0, 0x1000) for n in NAMES},
                                                     extra_cmds=[g.dylib_cmd(LC_REEXPORT_DYLIB,
                                                                             "/usr/lib/system/libsystem_c.dylib")])},
                               good),
        "provider_missing_one": ({MAIN: e, LIB: c.flat_provider(LIB, NAMES[1:])}, good),
    }


def run_store(t, d, tag, store):
    args = ["--main", MAIN]
    for ipath, data in sorted(store.items()):
        f = os.path.join(d, tag + "-" + os.path.basename(ipath))
        with open(f, "wb") as fh:
            fh.write(data)
        args += ["--image", ipath + "=" + f]
    args += ["--slide", MAIN + "=0x8000", "--slide", LIB + "=0x200000000"]
    return c.tplan(t, args)


def main():
    vec = c.load("spec/dynamic/vectors/samples.json")
    t = c.tplan_bin()
    b = builds()
    keep = sys.argv[sys.argv.index("--keep") + 1] if "--keep" in sys.argv else None
    d = keep or tempfile.mkdtemp(prefix="c02-samples-")
    os.makedirs(d, exist_ok=True)
    fails = 0
    for s in vec["macho"]:
        neg, pos = b[s["build"]]
        code, doc = run_store(t, d, s["id"], neg)
        got = {"exit": code}
        got.update({k: doc.get(k) for k in s["expect"] if k != "exit"} if isinstance(doc, dict) else {})
        pcode, pdoc = run_store(t, d, s["id"] + ".control", pos)
        ok = got == s["expect"] and pcode == 0 and pdoc.get("status") == "ok"
        fails += not ok
        print("%s %-24s %s control=%s" % ("PASS" if ok else "FAIL", s["id"], json.dumps(got, sort_keys=True),
                                          pdoc.get("status") if isinstance(pdoc, dict) else pdoc))
    if not keep:
        for f in os.listdir(d):
            os.unlink(os.path.join(d, f))
        os.rmdir(d)
    print("samples.py: %d macho samples, %d failed" % (len(vec["macho"]), fails))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
