#!/usr/bin/env python3
"""Write an empty raw disk image with one MBR partition (FAT32 LBA, type 0x0c).

usage: mbr.py <image> <size_mib>   -> partition starts at 1 MiB, runs to the end.
The FAT filesystem itself is created with mtools at offset 1 MiB (see media.sh).
Original code (Apache-2.0), H01.
"""
import struct
import sys

SECTOR = 512
START_LBA = 2048


def mbr(total_sectors: int) -> bytes:
    if total_sectors <= START_LBA or total_sectors > 0xFFFFFFFF:
        raise ValueError("bad disk size")
    count = total_sectors - START_LBA
    # status 0x80 (bootable), CHS fields unused (0xfe 0xff 0xff = LBA only)
    entry = struct.pack("<B3sB3sII", 0x80, b"\xfe\xff\xff", 0x0C,
                        b"\xfe\xff\xff", START_LBA, count)
    table = entry + bytes(16 * 3)
    # 440 bytes code, 4 byte disk signature, 2 reserved, table, 0x55aa
    return bytes(440) + struct.pack("<I", 0x54495231) + bytes(2) + table + b"\x55\xaa"


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    path, mib = sys.argv[1], int(sys.argv[2])
    if not 2 <= mib <= 4096:
        print("size_mib must be 2..4096", file=sys.stderr)
        return 2
    total = mib * 1024 * 1024 // SECTOR
    block = mbr(total)
    assert len(block) == SECTOR
    with open(path, "wb") as f:
        f.write(block)
        f.truncate(total * SECTOR)
    return 0


if __name__ == "__main__":
    sys.exit(main())
