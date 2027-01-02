#!/usr/bin/env python3
"""Make a broken copy of a generated RuneMagA LC_CTYPE for the negative tests.

  mutate.py IN OUT magic     first magic byte changed ("RuneMagA" -> "XuneMagA")
  mutate.py IN OUT overlap   share an endpoint between runetype ranges
  mutate.py IN OUT overlap-maplower | overlap-mapupper   same for case maps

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
    elif kind in ("overlap", "overlap-maplower", "overlap-mapupper"):
        nt, nl, nu = struct.unpack_from(">i4xi4xi", b, HEADER_A)
        skip, count = {"overlap": (0, nt), "overlap-maplower": (nt, nl),
                       "overlap-mapupper": (nt + nl, nu)}[kind]
        if count < 2:
            raise SystemExit(f"mutate.py: {kind} needs two ranges")
        first = RANGES_A + skip * 16
        # Inclusive endpoints: a single shared code point is already invalid.
        b[first + 16:first + 20] = b[first + 4:first + 8]
    else:
        raise SystemExit(f"mutate.py: unknown kind {kind}")
    return bytes(b)


if __name__ == "__main__":
    src, dst, kind = sys.argv[1:4]
    open(dst, "wb").write(mutate(open(src, "rb").read(), kind))
