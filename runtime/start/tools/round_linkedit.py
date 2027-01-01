#!/usr/bin/env python3
"""Round __LINKEDIT vmsize up to 16 KiB in a thin arm64 Mach-O, in place.

ld64.lld leaves __LINKEDIT's vmsize at its file size; C03 (like A06) maps whole 16 KiB
pages only and refuses it ("segment not aligned to the translation granule"). A kernel
rounds this at map time; until C03 does, the C05 fixtures carry the rounded size. Only
that one field of that one segment changes, and only when the segment is last in VA.
"""
import struct
import sys

PAGE = 0x4000
LC_SEGMENT_64 = 0x19


def main(path):
    b = bytearray(open(path, "rb").read())
    magic, _, _, _, ncmds, _, _, _ = struct.unpack_from("<IiiIIIII", b, 0)
    assert magic == 0xFEEDFACF, "not a 64-bit Mach-O"
    off, segs = 32, []
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", b, off)
        if cmd == LC_SEGMENT_64:
            name = b[off + 8:off + 24].rstrip(b"\0").decode()
            vmaddr, vmsize = struct.unpack_from("<QQ", b, off + 24)
            segs.append((name, vmaddr, vmsize, off))
        off += size
    le = [s for s in segs if s[0] == "__LINKEDIT"]
    assert len(le) == 1, "want exactly one __LINKEDIT"
    name, vmaddr, vmsize, at = le[0]
    assert vmaddr == max(s[1] for s in segs), "__LINKEDIT is not the last segment"
    struct.pack_into("<Q", b, at + 32, (vmsize + PAGE - 1) & ~(PAGE - 1))
    open(path, "wb").write(b)


if __name__ == "__main__":
    for p in sys.argv[1:]:
        main(p)
