#!/usr/bin/env python3
"""A04 packer: wrap raw AArch64 code in a thin synthetic arm64 MH_EXECUTE.

Original code written for Tirol. Standard library only. It does not import or
call the kernel/image parser. Every field is written explicitly little-endian.

Layout (byte offsets in the file):
    0x000  mach_header_64                 32 bytes
    0x020  LC_SEGMENT_64 __TEXT           72 bytes, no sections, R-X
    0x068  LC_UNIXTHREAD                 288 bytes, ARM_THREAD_STATE64, 68 words
    0x188  zero padding to 0x190
    0x190  code (entry point)

__TEXT maps file [0, filesize) at VA 0x100000000 with vmsize rounded up to
16 KiB. Thread state is all zero except pc: the kernel owns sp, cpsr and the
other registers.
"""
import struct
import sys

MH_MAGIC_64 = 0xFEEDFACF
CPU_TYPE_ARM64 = 0x0100000C
CPU_SUBTYPE_ARM64_ALL = 0
MH_EXECUTE = 2
MH_NOUNDEFS = 0x1
LC_SEGMENT_64 = 0x19
LC_UNIXTHREAD = 0x5
ARM_THREAD_STATE64 = 6
ARM_THREAD_STATE64_COUNT = 68          # 32-bit words: x0-x28, fp, lr, sp, pc, cpsr, pad
VM_PROT_READ, VM_PROT_EXECUTE = 1, 4

PAGE = 0x4000
BASE = 0x1_0000_0000
HEADER_SIZE = 32
SEGMENT_SIZE = 72
THREAD_SIZE = 16 + ARM_THREAD_STATE64_COUNT * 4
CODE_OFFSET = 0x190
MAX_CODE = PAGE - CODE_OFFSET           # keep everything inside one text page


def pack(code: bytes) -> bytes:
    if not code or len(code) % 4:
        raise ValueError("code must be a non-empty multiple of 4 bytes")
    if len(code) > MAX_CODE:
        raise ValueError("code does not fit in one 16 KiB page")
    sizeofcmds = SEGMENT_SIZE + THREAD_SIZE
    assert HEADER_SIZE + sizeofcmds <= CODE_OFFSET
    filesize = CODE_OFFSET + len(code)
    vmsize = (filesize + PAGE - 1) // PAGE * PAGE
    pc = BASE + CODE_OFFSET

    out = bytearray()
    out += struct.pack("<IIIIIIII", MH_MAGIC_64, CPU_TYPE_ARM64, CPU_SUBTYPE_ARM64_ALL,
                       MH_EXECUTE, 2, sizeofcmds, MH_NOUNDEFS, 0)
    out += struct.pack("<II16sQQQQIIII", LC_SEGMENT_64, SEGMENT_SIZE, b"__TEXT",
                       BASE, vmsize, 0, filesize,
                       VM_PROT_READ | VM_PROT_EXECUTE, VM_PROT_READ | VM_PROT_EXECUTE, 0, 0)
    out += struct.pack("<IIII", LC_UNIXTHREAD, THREAD_SIZE, ARM_THREAD_STATE64,
                       ARM_THREAD_STATE64_COUNT)
    state = bytearray(ARM_THREAD_STATE64_COUNT * 4)
    struct.pack_into("<Q", state, 32 * 8, pc)   # x0..x28, fp, lr, sp precede pc
    out += state
    out += bytes(CODE_OFFSET - len(out))
    out += code
    assert len(out) == filesize
    return bytes(out)


def main(argv):
    if len(argv) != 3:
        sys.exit("usage: pack.py CODE.bin OUT.macho")
    with open(argv[1], "rb") as f:
        image = pack(f.read())
    with open(argv[2], "wb") as f:
        f.write(image)


if __name__ == "__main__":
    main(sys.argv)
