#!/usr/bin/env python3
"""Negative-control mutations of a generated LC_COLLATE file (original, Apache-2.0).

  mutate.py IN OUT swap A,B     exchange the level-0 char-table weights of bytes A and B
  mutate.py IN OUT truncate     drop the last 4 bytes
  mutate.py IN OUT magic        change the "DARWIN 1.0" format string

The char table starts after the 12-byte format string, the 12-byte version
field and the 144-byte collate_info_t; each byte has COLL_WEIGHTS_MAX (10)
little-endian int32 weights.
"""
import sys

CHAR_TABLE, WEIGHTS = 12 + 12 + 144, 10


def main(argv):
    if len(argv) < 3:
        print(__doc__); return 2
    b = bytearray(open(argv[0], "rb").read())
    if argv[2] == "swap":
        x, y = (int(v, 0) for v in argv[3].split(","))
        ox, oy = CHAR_TABLE + 4 * WEIGHTS * x, CHAR_TABLE + 4 * WEIGHTS * y
        b[ox:ox + 4], b[oy:oy + 4] = b[oy:oy + 4], b[ox:ox + 4]
        if b[ox:ox + 4] == b[oy:oy + 4]:
            raise SystemExit("MUTATE_NOOP: weights already equal")
    elif argv[2] == "truncate":
        del b[-4:]
    elif argv[2] == "magic":
        b[0:6] = b"DARWIX"
    else:
        print(__doc__); return 2
    open(argv[1], "wb").write(b)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
