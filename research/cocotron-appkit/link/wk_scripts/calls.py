# SPDX-License-Identifier: Apache-2.0
"""Read direct ARM64 selector calls in pinned Sparkle release-note paths."""

import hashlib
import struct
import sys
from pathlib import Path

image = Path(sys.argv[1]).read_bytes()
if (
    hashlib.sha256(image).hexdigest()
    != "88509b64a869e45bc02ffea26219caf3824c0003356cd0f8d0bb9798480b9148"
):
    raise ValueError("expected pinned thin Sparkle")
# VM addresses equal file offsets for these sections of this image.
for name, start, end in [
    ("legacy-init", 0x25D20, 0x25ED4),
    ("legacy", 0x2858, 0x2D24),
    ("modern-init", 0x27224, 0x27640),
    ("modern", 0x4888, 0x5294),
]:
    for pc in range(start, end, 4):
        (op,) = struct.unpack_from("<I", image, pc)
        if op >> 26 not in (0b100101, 0b000101):
            continue
        target = pc + 4 * (((op & 0x3FFFFFF) ^ 0x2000000) - 0x2000000)
        if not 0x34C00 <= target < 0x3A680:
            continue
        page, load = struct.unpack_from("<II", image, target)
        if page & 0x9F00001F != 0x90000001 or load & 0xFFC003FF != 0xF9400021:
            raise ValueError(hex(target))
        pages = ((page >> 5 & 0x7FFFF) << 2) | (page >> 29 & 3)
        slot = (target & ~4095) + pages * 4096 + (load >> 10 & 4095) * 8
        (ref,) = struct.unpack_from("<Q", image, slot)
        if not 0x62F08 <= slot < 0x64CC8 or not 0x46356 <= ref < 0x4E635:
            raise ValueError(hex(ref))
        print(name, hex(pc), image[ref : image.index(0, ref)].decode())
