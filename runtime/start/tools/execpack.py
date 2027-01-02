"""Bundle trusted --verify-signatures tstart outputs for the C05 child harness."""
from pathlib import Path
import struct
import sys

PAGE = 0x4000
BASE = 0x50000000
LIMIT = 0x5e800000 - BASE  # reserve 24 MiB for the second live exec
MAGIC = b"C05EXEC1"


def snapshot(folder):
    # These are trusted boot inputs, like launch.bin itself. Keep only the
    # mapped frames and derive the lookup key from the main handoff.
    desc = (folder / "launch.bin").read_bytes()
    ram = (folder / "ram.bin").read_bytes()
    d = struct.unpack(f"<{len(desc)//8}Q", desc)
    if (desc[:8] != b"TLAUNCH0" or d[6] != 6 or not d[15] or d[4] or
            not 0 < d[5] <= 1536 or len(d) != 16 + 3*d[5] or d[13] != len(ram)):
        raise ValueError("expected verified C05 launch")
    pages = {}
    frames = bytearray()
    tables = {0, 0x120000000 >> 36, 0xfffffc000 >> 36}
    leaves = {0x120000000 >> 25, 0xfffffc000 >> 25, 0xfffff4000 >> 25}
    for va, pa, perm in zip(d[16::3], d[17::3], d[18::3]):
        off = pa - d[12]
        if (va % PAGE or va >= 1 << 47 or va in pages or perm not in (1, 3, 5)
                or off % PAGE or not 0 <= off <= len(ram) - PAGE
                or 0x40000000 <= va < 0x60000000 or va >> 25 == 4
                or 0x120000000 <= va < 0x130000000
                or va in (0x0a000000, 0xfffffc000, 0xfffff4000)):
            raise ValueError("invalid frame")
        tables.add(va >> 36)
        leaves.add(va >> 25)
        pages[va] = (perm, len(frames))
        frames.extend(ram[off:off+PAGE])
    if len(tables) + len(leaves) > 48 or pages[d[3]][0] != 1 or pages[d[1] & -PAGE][0] != 5:
        raise ValueError("invalid mappings")
    h = pages[d[3]][1]
    pos, size = struct.unpack_from("<II", frames, h+88)
    if pos + size > PAGE or not 0 < size < 1024:
        raise ValueError("invalid main path")
    path = frames[h+pos:h+pos+size]
    if not path.startswith(b"/") or 0 in path:
        raise ValueError("expected absolute main path")
    # Leave the original Apple strings and vector intact above a new block.
    sp = d[2]
    # A stack immediately above the arena would put its guard inside it.
    bottom = sp & -PAGE
    while bottom - PAGE in pages:
        bottom -= PAGE
    if bottom == 0x130000000:
        raise ValueError("exec arena overlaps stack guard")
    for va in range((sp - 0x14000) & -PAGE, sp + 1, PAGE):
        if pages[va][0] != 3:
            raise ValueError("insufficient stack")
    return bytes(path), desc, frames


def pack(out, folders):
    if not 1 <= len(folders) <= 8:
        raise ValueError("expected 1 to 8 launches")
    seen = set()
    with out.open("wb") as f:
        f.write(struct.pack("<8sQ", MAGIC, len(folders)))
        offset = PAGE
        for i, folder in enumerate(folders):
            path, desc, frames = snapshot(folder)
            if path in seen or offset + 0x10000 + len(frames) > LIMIT:
                raise ValueError("duplicate path or oversized bundle")
            seen.add(path)
            f.seek(16 + 1040*i)
            f.write(struct.pack("<QQ1024s", offset, len(path), path))
            f.seek(offset)
            f.write(desc)
            f.seek(offset + 0x10000)
            f.write(frames)
            offset += 0x10000 + len(frames)


if __name__ == "__main__":
    pack(Path(sys.argv[1]), [Path(arg) for arg in sys.argv[2:]])
