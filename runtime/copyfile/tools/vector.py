#!/usr/bin/env python3
"""Writes vectors/pack.json: the L13 fixture and the AppleDouble file COPYFILE_PACK must make
of it. An independent second implementation of the layout (README, "AppleDouble layout"), so
the Rust packer is checked against something it did not produce. Usage: tools/vector.py > vectors/pack.json"""
import hashlib, json, struct

DATA = b"Tirol copyfile fixture\n"
# Set in this order; K05 lists xattrs in creation order, so sorting is observable.
XATTRS = [
    (b"com.example.zeta", b"last"),
    (b"com.apple.FinderInfo", b"TEXTttxt" + bytes(24)),
    (b"com.example.alpha", b"first value"),
    (b"com.example.empty", b""),
    (b"com.apple.ResourceFork", bytes((i * 7 + 3) % 256 for i in range(300))),
    (b"com.apple.metadata:kMDItemWhereFroms", bytes.fromhex("62706c6973743030a1015f1010")),
]

def pack(xattrs):
    d = dict(xattrs)
    finfo = d.get(b"com.apple.FinderInfo", bytes(32))
    rsrc = d.get(b"com.apple.ResourceFork", b"")
    attrs = sorted((n, v) for n, v in xattrs
                   if n not in (b"com.apple.FinderInfo", b"com.apple.ResourceFork"))
    entries = b""
    data = b""
    start = 120 + sum((11 + len(n) + 1 + 3) // 4 * 4 for n, _ in attrs)
    for n, v in attrs:
        off, ln = (start + len(data), len(v)) if v else (0, 0)
        e = struct.pack(">IIHB", off, ln, 0, len(n) + 1) + n + b"\0"
        entries += e + bytes(-len(e) % 4)
        data += v
    end = start + len(data)
    hdr = struct.pack(">II16sH", 0x00051607, 0x00020000, b"Mac OS X        ", 2)
    hdr += struct.pack(">III", 9, 50, end - 50) + struct.pack(">III", 2, end, len(rsrc))
    hdr += finfo + bytes(2)
    hdr += struct.pack(">4sIIII12sHH", b"ATTR", 0, end, start, len(data), bytes(12), 0, len(attrs))
    out = hdr + entries + data + rsrc
    assert len(hdr) == 120 and len(out) == end + len(rsrc)
    return out

packed = pack(XATTRS)
print(json.dumps({
    "v": 0,
    "ticket": "L13",
    "what": "copyfile(src, dst, NULL, COPYFILE_PACK|COPYFILE_XATTR) of fixture; expect = dst bytes",
    "fixture": {
        "data": DATA.hex(),
        "xattrs": [{"name": n.decode(), "value": v.hex()} for n, v in XATTRS],
    },
    "expect": {"size": len(packed), "sha256": hashlib.sha256(packed).hexdigest(), "hex": packed.hex()},
    "mac": "pending: tools/probe.c output from the reference Mac (coordinator)",
}, indent=1))
