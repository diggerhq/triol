"""Make the malformed-fixup fixture: copy a dylib and move its one classic bind from its
writable segment into __TEXT (segment 0), keeping the offset. Every other byte stays the
same. C03 must refuse the result before mapping anything (a bind outside a writable
segment of its own image).

    python3 -I tools/malform.py IN OUT

Original, Apache-2.0. Reads only the Mach-O header fields it needs (little-endian arm64).
"""
import struct
import sys

LC_SEGMENT_64 = 0x19
LC_DYLD_INFO_ONLY = 0x80000022


def uleb(b, i):
    v = s = 0
    while True:
        c = b[i]
        i += 1
        v |= (c & 0x7F) << s
        s += 7
        if not c & 0x80:
            return v, i


def main(src, dst):
    b = bytearray(open(src, "rb").read())
    magic, _, _, _, ncmds, _, _, _ = struct.unpack_from("<IiiIIIII", b, 0)
    if magic != 0xFEEDFACF:
        sys.exit("not a 64-bit Mach-O")
    off, segs, info = 32, [], None
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", b, off)
        if cmd == LC_SEGMENT_64:
            segs.append(b[off + 8:off + 24].rstrip(b"\0").decode())
        elif cmd == LC_DYLD_INFO_ONLY:
            info = struct.unpack_from("<10I", b, off + 8)
        off += size
    if info is None or segs[:1] != ["__TEXT"]:
        sys.exit("need LC_DYLD_INFO_ONLY and __TEXT first")
    bind_off, bind_size = info[2], info[3]
    i, end, hits = bind_off, bind_off + bind_size, []
    while i < end:
        op, imm = b[i] & 0xF0, b[i] & 0x0F
        at = i
        i += 1
        if op == 0x00:  # DONE
            break
        if op in (0x10, 0x20, 0x30, 0x50, 0x90):  # ordinal imm, type imm, bind
            continue
        if op == 0x40:  # SET_SYMBOL_TRAILING_FLAGS_IMM
            i = b.index(0, i) + 1
        elif op == 0x70:  # SET_SEGMENT_AND_OFFSET_ULEB
            hits.append((at, imm))
            _, i = uleb(b, i)
        else:
            sys.exit(f"bind opcode {b[at]:#x} not expected in this fixture")
    if len(hits) != 1:
        sys.exit(f"want one SET_SEGMENT_AND_OFFSET, found {len(hits)}")
    at, seg = hits[0]
    if seg == 0 or not segs[seg].startswith("__DATA"):
        sys.exit(f"bind already targets {segs[seg]}")
    b[at] = 0x70  # segment 0: __TEXT, read-only and executable
    open(dst, "wb").write(bytes(b))
    print(f"{dst}: bind at {at:#x} moved from {segs[seg]} to __TEXT")


if __name__ == "__main__":
    main(*sys.argv[1:])
