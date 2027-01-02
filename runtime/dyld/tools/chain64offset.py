#!/usr/bin/env python3
"""Rewrite a Mach-O's chained fixups from DYLD_CHAINED_PTR_64 (2, what ld64.lld emits) to
DYLD_CHAINED_PTR_64_OFFSET (6, what Apple's ld64 emits for arm64 macOS): same bit layout,
but a rebase target is an offset from the image's base instead of a vmaddr.
Usage: chain64offset.py IN OUT. Original code, Apache-2.0. Format facts from the public
<mach-o/fixup-chains.h> layout.
"""
import struct
import sys

LC_SEGMENT_64 = 0x19
LC_DYLD_CHAINED_FIXUPS = 0x80000034


def main(src, dst):
    d = bytearray(open(src, "rb").read())
    magic, _, _, _, ncmds, _, _, _ = struct.unpack_from("<IiiIIIII", d, 0)
    assert magic == 0xFEEDFACF, "not a 64-bit Mach-O"
    segs, chained, off = [], None, 32
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", d, off)
        if cmd == LC_SEGMENT_64:
            name = d[off + 8:off + 24].rstrip(b"\0").decode()
            vmaddr, vmsize, fileoff, filesize = struct.unpack_from("<QQQQ", d, off + 24)
            segs.append((name, vmaddr, vmsize, fileoff, filesize))
        elif cmd == LC_DYLD_CHAINED_FIXUPS:
            chained = struct.unpack_from("<II", d, off + 8)
        off += size
    assert chained, "no LC_DYLD_CHAINED_FIXUPS"
    base = next(s[1] for s in segs if s[0] == "__TEXT")
    c0 = chained[0]
    starts = c0 + struct.unpack_from("<I", d, c0 + 4)[0]
    nseg = struct.unpack_from("<I", d, starts)[0]
    rebased = binds = 0
    for i in range(nseg):
        so = struct.unpack_from("<I", d, starts + 4 + 4 * i)[0]
        if so == 0:
            continue
        p = starts + so
        _, psize, fmt, segoff, _, npages = struct.unpack_from("<IHHQIH", d, p)
        assert fmt == 2, "segment %d: pointer format %d, want 2" % (i, fmt)
        struct.pack_into("<H", d, p + 6, 6)
        seg = next(s for s in segs if s[1] - base <= segoff < s[1] - base + max(s[2], 1))
        for pg in range(npages):
            start = struct.unpack_from("<H", d, p + 22 + 2 * pg)[0]
            if start == 0xFFFF:
                continue
            assert not start & 0x8000, "multi-start pages are not produced by lld"
            vmoff = segoff + pg * psize + start
            while True:
                fo = seg[3] + (vmoff - (seg[1] - base))
                v = struct.unpack_from("<Q", d, fo)[0]
                nxt = (v >> 51) & 0xFFF
                if v >> 63:
                    binds += 1
                else:
                    target = v & ((1 << 36) - 1)
                    assert target >= base, "rebase target below the image base"
                    v = (v & ~((1 << 36) - 1)) | (target - base)
                    struct.pack_into("<Q", d, fo, v)
                    rebased += 1
                if nxt == 0:
                    break
                vmoff += nxt * 4
    open(dst, "wb").write(d)
    print("%s: %d rebases, %d binds, format 2 -> 6" % (dst, rebased, binds))


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
