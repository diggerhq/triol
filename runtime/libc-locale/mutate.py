#!/usr/bin/env python3
"""Make a broken copy of a generated RuneMagA LC_CTYPE for the negative tests.

  mutate.py IN OUT magic     first magic byte changed ("RuneMagA" -> "XuneMagA")
  mutate.py IN OUT overlap   second runetype range starts inside the first

Original code (Apache-2.0).
"""
import struct, sys

HEADER_A = 8 + 32 + 3 * 4 + 3 * 256 * 4   # magic, encoding, 3 slots, 3 tables
RANGES_A = HEADER_A + 10 * 4               # counts, fake pointers, variable, classes


def mutate(data, kind):
    b = bytearray(data)
    if b[:8] != b"RuneMagA":
        raise SystemExit("mutate.py: input is not a RuneMagA file")
    if kind == "magic":
        b[0] = ord("X")
    elif kind == "overlap":
        (n,) = struct.unpack_from(">i", b, HEADER_A)
        if n < 2:
            raise SystemExit("mutate.py: need two runetype ranges")
        lo0, hi0 = struct.unpack_from(">ii", b, RANGES_A)
        lo1, hi1 = struct.unpack_from(">ii", b, RANGES_A + 16)
        struct.pack_into(">i", b, RANGES_A + 16, hi0)   # range 1 now begins at range 0's max
    else:
        raise SystemExit(f"mutate.py: unknown kind {kind}")
    return bytes(b)


if __name__ == "__main__":
    src, dst, kind = sys.argv[1:4]
    open(dst, "wb").write(mutate(open(src, "rb").read(), kind))
