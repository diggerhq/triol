# SPDX-License-Identifier: Apache-2.0
"""Check changed content and encode the original fully opaque host rows."""

import struct
import sys
import zlib
from hashlib import sha256
from pathlib import Path


def chunk(tag, payload):
    return (
        struct.pack(">I", len(payload))
        + tag
        + payload
        + struct.pack(">I", zlib.crc32(tag + payload))
    )


def check(work):
    width, height = 416, 184
    stride = 4 * width
    frames = []
    for name in ("first", "second"):
        raw = (work / (name + ".rgba")).read_bytes()
        if len(raw) != stride * height or raw[3::4] != b"\xff" * (width * height):
            raise ValueError("wrong size or incomplete opaque background")
        frames.append(raw)
        header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
        scan = b"".join(
            b"\x00" + raw[i : i + stride] for i in range(0, len(raw), stride)
        )
        png = (
            b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(scan, 9))
            + chunk(b"IEND", b"")
        )
        (work / (name + ".png")).write_bytes(png)
        print(name, sha256(raw).hexdigest())
    a, b = frames
    changed = [i // 4 for i in range(0, len(a), 4) if a[i : i + 4] != b[i : i + 4]]
    if len(changed) < 500 or any(i // width >= 115 or i % width < 32 for i in changed):
        raise ValueError("stale frame or unrelated pixels changed")
    print("changed pixels", len(changed))


if __name__ == "__main__":
    check(Path(sys.argv[1]))
