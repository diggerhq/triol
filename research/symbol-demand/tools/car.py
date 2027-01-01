"""Custom symbol sets in compiled asset catalogs (Assets.car).

Original code (stdlib only). An Assets.car is a BOM store; format facts come
from public community descriptions and were checked by reading every
catalog in the pinned corpus. BOM header: "BOMStore", then big-endian u32
version, block count, index offset/length, variables offset/length. The
block index is a count and (address, length) pairs; variables are a count and
(block index, name length, name). Trees ("tree" magic) point at paged nodes:
is-leaf u16, count u16, forward u32, backward u32, then (value block, key
block) pairs; inner nodes descend through their first child.

Catalog variables used: KEYFORMAT (little-endian "kfmt", version, count, then
attribute ids), FACETKEYS (key: facet name; value: hot spot u16 x2, attribute
count u16, (attribute id u16, value u16) pairs) and RENDITIONS (key: one u16
per KEYFORMAT attribute; value: a CSI header "ISTC" whose layout u16 sits at
offset 36 and pixel format at 24). Attribute 17 is the identifier that ties a
facet to its renditions. A custom symbol ("symbol set") is a facet with a
rendition of layout 1017 (vector glyph, pixel format 'SVG '); layout 9 SVG is
an ordinary vector image and is not counted.

Custom symbols are names an app ships itself, resolved by `+imageNamed:` or
`Image(_:)`, not by the system catalog; they are published separately so the
system set is not blamed for them.
"""
import struct

VECTOR_GLYPH = 1017
IDENTIFIER = 17


class CarError(ValueError):
    pass


def _bom(b):
    if b[:8] != b"BOMStore" or len(b) < 32:
        raise CarError("not a BOM store")
    _ver, _nblk, io, _il, vo, _vl = struct.unpack_from(">6I", b, 8)
    n = struct.unpack_from(">I", b, io)[0]
    blocks = [struct.unpack_from(">II", b, io + 4 + 8 * i) for i in range(n)]
    nv = struct.unpack_from(">I", b, vo)[0]
    p, variables = vo + 4, {}
    for _ in range(nv):
        idx, ln = struct.unpack_from(">IB", b, p)
        variables[b[p + 5:p + 5 + ln].decode("latin-1")] = idx
        p += 5 + ln
    return blocks, variables


def _block(b, blocks, i):
    if i >= len(blocks):
        raise CarError("block index out of range")
    a, ln = blocks[i]
    if a + ln > len(b):
        raise CarError("block past end")
    return b[a:a + ln]


def _tree(b, blocks, idx):
    t = _block(b, blocks, idx)
    if t[:4] != b"tree":
        raise CarError("not a tree")
    node = _block(b, blocks, struct.unpack_from(">I", t, 8)[0])
    for _ in range(64):
        leaf = struct.unpack_from(">H", node, 0)[0]
        if leaf:
            break
        node = _block(b, blocks, struct.unpack_from(">I", node, 12)[0])
    out, seen = [], 0
    while True:
        _leaf, cnt, fwd, _bwd = struct.unpack_from(">HHII", node, 0)
        for i in range(cnt):
            v, k = struct.unpack_from(">II", node, 12 + 8 * i)
            out.append((_block(b, blocks, k), _block(b, blocks, v)))
        seen += 1
        if not fwd or seen > len(blocks):
            return out
        node = _block(b, blocks, fwd)


def symbol_sets(b):
    """Names of the custom symbol sets in one Assets.car."""
    blocks, variables = _bom(b)
    for need in ("KEYFORMAT", "FACETKEYS", "RENDITIONS"):
        if need not in variables:
            return []
    kf = _block(b, blocks, variables["KEYFORMAT"])
    n = struct.unpack_from("<I", kf, 8)[0]
    attrs = struct.unpack_from(f"<{n}I", kf, 12)
    if IDENTIFIER not in attrs:
        return []
    ids = set()
    for k, v in _tree(b, blocks, variables["RENDITIONS"]):
        if len(k) < 2 * n or v[:4] != b"ISTC":
            continue
        key = dict(zip(attrs, struct.unpack_from(f"<{n}H", k, 0)))
        if struct.unpack_from("<H", v, 36)[0] == VECTOR_GLYPH:
            ids.add(key[IDENTIFIER])
    out = []
    for k, v in _tree(b, blocks, variables["FACETKEYS"]):
        na = struct.unpack_from("<H", v, 4)[0]
        a = dict(struct.unpack_from("<HH", v, 6 + 4 * i) for i in range(na))
        if a.get(IDENTIFIER) in ids:
            out.append(k.rstrip(b"\0").decode("utf-8", "replace"))
    return sorted(set(out))
