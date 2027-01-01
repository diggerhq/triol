"""Write a mutated copy of an arm64 Mach-O object for negative controls.

modes: info=<hex>     set record 0's info word
       flip=<bit>     flip one bit of record 0's info word
       swapenc        give record 0 the other encoding's info word
       length=+1      add one to record 0's length
       pad=<hex>      set record 0's info padding word
       isa=<symbol>   point record 0's isa relocation at another symbol
"""
import struct
import sys

sys.path.insert(0, __import__("os").path.dirname(__file__))
import cfstring_check as cc  # noqa: E402


def main(src, dst, mode):
    buf = bytearray(open(src, "rb").read())
    sections, syms = cc.parse(bytes(buf))
    cf = next(s for s in sections if s["name"] == "__DATA,__cfstring")
    base = cf["off"]
    key, _, arg = mode.partition("=")
    info = struct.unpack_from("<I", buf, base + 8)[0]
    if key == "info":
        struct.pack_into("<I", buf, base + 8, int(arg, 16))
    elif key == "flip":
        struct.pack_into("<I", buf, base + 8, info ^ (1 << int(arg)))
    elif key == "swapenc":
        struct.pack_into("<I", buf, base + 8, {0x7C8: 0x7D0, 0x7D0: 0x7C8}[info])
    elif key == "length":
        n = struct.unpack_from("<Q", buf, base + 24)[0]
        struct.pack_into("<Q", buf, base + 24, n + int(arg))
    elif key == "pad":
        struct.pack_into("<I", buf, base + 12, int(arg, 16))
    elif key == "isa":
        idx = next(i for i, s in enumerate(syms) if s["name"] == arg)
        for i in range(cf["nreloc"]):
            off = cf["reloff"] + 8 * i
            addr, rinfo = struct.unpack_from("<iI", buf, off)
            if addr == 0:
                struct.pack_into("<I", buf, off + 4, (rinfo & ~0xFFFFFF) | idx)
    else:
        raise SystemExit(f"unknown mode {mode}")
    open(dst, "wb").write(buf)


if __name__ == "__main__":
    main(*sys.argv[1:4])
