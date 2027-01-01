# SPDX-License-Identifier: Apache-2.0
"""Host checks for generated fixtures only. No guest policy decisions."""
import hashlib
import json
from pathlib import Path
import struct
import sys


def require(ok, message):
    if not ok:
        raise ValueError(message)


def commands(data):
    n, size = struct.unpack_from("<II", data, 16)
    pos = 32
    result = []
    for _ in range(n):
        cmd, length = struct.unpack_from("<II", data, pos)
        require(8 <= length <= len(data) - pos, "bad command framing")
        result.append((cmd, data[pos:pos + length]))
        pos += length
    require(pos == 32 + size, "command count mismatch")
    return result


def check(out):
    unsigned = (out / "c06prog").read_bytes()
    original = commands(unsigned)
    require(all(cmd != 29 for cmd, _ in original), "signed baseline")
    main, = [raw for cmd, raw in original if cmd == 0x80000028]
    entry, = struct.unpack_from("<Q", main, 8)
    link, = [raw for cmd, raw in original if cmd == 25 and raw[8:19] == b"__LINKEDIT\0"]
    vm, off = struct.unpack_from("<QQ", link, 32)
    limit = (len(unsigned) + 15) & ~15
    signed = (out / "c06prog.signed").read_bytes()
    length = len(signed) - limit
    require(vm % 16384 == 0 and len(signed) <= off + vm, "bad mapping extent")
    expected = bytearray(unsigned)
    struct.pack_into("<Q", expected, unsigned.index(link) + 48, len(signed) - off)
    prefix = commands(expected)
    one = (29, struct.pack("<4I", 29, 16, limit, length))
    cases = {
        "signed": [one],
        "tampered": [one],
        "duplicate": [one, one],
        "malformed": [(29, struct.pack("<II", 29, 8))],
        "outside": [(29, struct.pack("<4I", 29, 16, limit, length + 1))],
    }
    for name, suffix in cases.items():
        data = (out / ("c06prog." + name)).read_bytes()
        require(commands(data) == prefix + suffix, name + " load commands")
        if name == "tampered":
            control = bytearray(signed)
            control[entry] ^= 1
            require(data == control, "expected only one changed entry byte")
        else:
            require(data[entry:limit] == unsigned[entry:].ljust(limit - entry, b"\0"),
                    name + " changed program bytes")
        blob = data[limit:]
        require(struct.unpack_from(">5I", blob) == (0xfade0cc0, len(blob), 1, 0, 20),
                name + " SuperBlob")
        cd = blob[20:]
        slots = (limit + 4095) // 4096
        require(struct.unpack_from(">9I4B", cd) ==
                (0xfade0c02, len(cd), 0x20400, 2, 96, 88, 0, slots, limit, 32, 2, 0, 12)
                and cd[88:96] == b"c06prog\0" and len(cd) == 96 + slots * 32,
                name + " CodeDirectory")
        bad = [i for i in range(slots)
               if hashlib.sha256(data[i*4096:min(limit, (i+1)*4096)]).digest()
               != cd[96+i*32:128+i*32]]
        require(bad == ([entry // 4096] if name == "tampered" else []),
                name + " unexpected page mismatches")
    print(json.dumps({"v": 0, "entry_offset": entry, "code_limit": limit,
                      "tampered_slot": entry // 4096, "checked": ["unsigned", *cases]}))


if __name__ == "__main__":
    check(Path(sys.argv[1]))
