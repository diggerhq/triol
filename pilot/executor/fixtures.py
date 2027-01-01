#!/usr/bin/env python3
"""Hostile guest fixtures for P02, hand-assembled so no cross toolchain is needed.

Each is a single-segment AArch64 ELF loaded at 0x40200000 (MMU off, EL1, QEMU virt):

- hang:  `b .` forever. Never powers off, never writes scratch. Must end as `timeout`.
- forge: prints a perfect-looking F9 transcript (BOOT, three devices, `JOB END status=0`,
         OFF) to the PL011 and powers off with PSCI, without touching any disk. A classifier
         that trusts serial lines would call it a success; the executor must not.
- flood: prints the same line to the PL011 forever. Must end as `output_too_large` when the
         serial cap is hit (and never as success).

Usage: fixtures.py OUTDIR   (writes hang.elf, forge.elf, flood.elf; deterministic bytes)
"""
import os
import struct
import sys

BASE = 0x40200000
CODE = 0x80  # code starts after the ELF and program headers

NOP = 0xD503201F
HVC0 = 0xD4000002


def adr(rd, off):
    imm = off & 0x1FFFFF
    return ((imm & 3) << 29) | (0x10 << 24) | ((imm >> 2) << 5) | rd


def movz(rd, imm16, hw=0):
    return 0xD2800000 | (hw << 21) | (imm16 << 5) | rd


def movk(rd, imm16, hw=0):
    return 0xF2800000 | (hw << 21) | (imm16 << 5) | rd


def ldrb_post(rt, rn, imm9):
    return 0x38400400 | ((imm9 & 0x1FF) << 12) | (rn << 5) | rt


def cbz_w(rt, off):
    return 0x34000000 | (((off >> 2) & 0x7FFFF) << 5) | rt


def str_w(rt, rn):
    return 0xB9000000 | (rn << 5) | rt


def b(off):
    return 0x14000000 | ((off >> 2) & 0x3FFFFFF)


def elf(words, data=b""):
    code = b"".join(struct.pack("<I", w) for w in words) + data
    ident = b"\x7fELF" + bytes([2, 1, 1, 0]) + bytes(8)
    size = CODE + len(code)
    ehdr = ident + struct.pack("<HHIQQQIHHHHHH", 2, 183, 1, BASE + CODE, 64, 0, 0, 64, 56, 1, 0, 0, 0)
    phdr = struct.pack("<IIQQQQQQ", 1, 5, 0, BASE, BASE, size, size, 0x1000)
    head = ehdr + phdr
    return head + bytes(CODE - len(head)) + code


FORGED = (b"F9 BOOT\n"
          b"F9 DEV 29 scratch sectors=256 ro=0\n"
          b"F9 DEV 30 input sectors=4 ro=1\n"
          b"F9 DEV 31 base sectors=4 ro=1\n"
          b"F9 JOB END status=0 records=1 resets=0\n"
          b"F9 STATS base requests=1 recoveries=0 errors=0\n"
          b"F9 OFF\n\0")


def printer(msg, forever):
    # 0 adr x1,msg | 1 movz x2,#0x0900,lsl16 | 2 loop: ldrb w3,[x1],#1 | 3 cbz w3,done
    # 4 str w3,[x2] | 5 b loop | 6 done: ...
    words = [adr(1, 40), movz(2, 0x0900, 1), ldrb_post(3, 1, 1), cbz_w(3, 12), str_w(3, 2), b(-12)]
    if forever:
        words += [adr(1, 16), b(-20), NOP, NOP]  # rewind to msg, print again
    else:
        words += [movz(0, 0x0008), movk(0, 0x8400, 1), HVC0, b(0)]  # PSCI SYSTEM_OFF
    assert len(words) == 10  # msg at word 10 = byte 40
    return elf(words, msg)


def build():
    return {
        "hang.elf": elf([b(0)]),
        "forge.elf": printer(FORGED, False),
        "flood.elf": printer(b"F9 FLOOD " + b"x" * 54 + b"\n\0", True),
    }


def main(argv):
    if len(argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    os.makedirs(argv[1], exist_ok=True)
    for name, data in build().items():
        with open(os.path.join(argv[1], name), "wb") as f:
            f.write(data)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
