#!/usr/bin/env python3
"""H03 image tools (original, Apache-2.0): build the fixture disk images from a host tree.

- hfs(): an HFS+ (H+) or HFSX (HX) volume, laid out from Apple Technical Note TN1150:
  volume header at 1024 and its copy 1024 bytes before the end, allocation bitmap, an empty
  extents-overflow B-tree, a catalog B-tree (leaves plus index levels as needed), one
  contiguous extent per file. Unjournaled, cleanly unmounted.
- udif(): wraps a partition as a UDIF image: data fork of raw chunks, all-zero runs as
  "ignore" chunks, one whole-disk blkx table in an XML resource plist, `koly` trailer,
  CRC-32 checksums.
- fat(): a universal Mach-O from thin slices, in the given order, with optional cpusubtype
  overrides (ld64.lld writes arm64e as subtype 0).

Every builder takes a `mut` dict of deliberate faults, used only by cases.py for negative
controls. No Apple tools or code are used; fsck.hfsplus and 7-Zip check the output.
"""
import base64
import hashlib
import os
import struct
import zlib

BS = 4096          # allocation block size
NS = 4096          # catalog and extents node size
DATE = 0xE5C2B880  # fixed HFS+ date (seconds since 1904) for reproducible images
S_IFDIR, S_IFREG, S_IFLNK = 0o040000, 0o100000, 0o120000


class Node:
    def __init__(self, name, kind, data=b"", mode=None, ftype=b"\0\0\0\0", creator=b"\0\0\0\0"):
        self.name, self.kind, self.data = name, kind, data
        self.mode = mode
        self.ftype, self.creator = ftype, creator
        self.children = []
        self.cnid = 0


def from_dir(path):
    """Tree of Node from a host directory (dirs, regular files, symlinks)."""
    root = Node("", "dir", mode=S_IFDIR | 0o755)

    def walk(p, node):
        for name in sorted(os.listdir(p)):
            full = os.path.join(p, name)
            if os.path.islink(full):
                c = Node(name, "link", os.readlink(full).encode(), S_IFLNK | 0o755, b"slnk", b"rhap")
            elif os.path.isdir(full):
                c = Node(name, "dir", mode=S_IFDIR | 0o755)
                walk(full, c)
            else:
                data = open(full, "rb").read()
                perm = 0o755 if os.access(full, os.X_OK) else 0o644
                c = Node(name, "file", data, S_IFREG | perm)
            node.children.append(c)

    walk(path, root)
    return root


def u16name(s):
    # HFS+ stores a POSIX ':' as '/'.
    return s.replace(":", "/").encode("utf-16-be")


def key(parent, name):
    n = u16name(name)
    return struct.pack(">HIH", 6 + len(n), parent, len(n) // 2) + n


def sort_key(parent, name, hfsx):
    units = [u for (u,) in struct.iter_unpack(">H", u16name(name))]
    if not hfsx:
        assert all(u < 0x80 for u in units), "H+ builder folds ASCII names only"
        units = [u + 32 if 0x41 <= u <= 0x5A else u for u in units]
    return (parent, units)


def bsd(mode):
    return struct.pack(">IIBBHI", 0, 0, 0, 0, mode, 0)


def fork(size, blocks, extents):
    ex = b"".join(struct.pack(">II", s, c) for s, c in extents)
    ex += b"\0" * (64 - len(ex))
    return struct.pack(">QII", size, blocks * BS if blocks else 0, blocks) + ex


def folder_rec(n, valence):
    r = struct.pack(">hHII", 1, 0, valence, n.cnid) + struct.pack(">5I", DATE, DATE, DATE, DATE, 0)
    r += bsd(n.mode) + b"\0" * 32 + struct.pack(">II", 0, 0)
    assert len(r) == 88
    return r


def file_rec(n, ext, mut):
    blocks = sum(c for _, c in ext)
    r = struct.pack(">hHII", 2, 0x0002, 0, n.cnid) + struct.pack(">5I", DATE, DATE, DATE, DATE, 0)
    r += bsd(n.mode)
    r += n.ftype + n.creator + struct.pack(">HhhH", 0, 0, 0, 0)  # FileInfo
    r += b"\0" * 16 + struct.pack(">II", 0, 0)
    size = len(n.data) + mut.get("file_size_extra", {}).get(n.name, 0)
    fblocks = blocks + mut.get("file_blocks_extra", {}).get(n.name, 0)
    r += fork(size, fblocks, ext) + fork(0, 0, [])
    assert len(r) == 248
    if n.name in mut.get("compressed", ()):
        r = r[:41] + b"\x20" + r[42:]
    return r


def thread_rec(kind, parent, name):
    n = u16name(name)
    return struct.pack(">hHIH", kind, 0, parent, len(n) // 2) + n


def node_bytes(kind, height, recs, flink=0, blink=0, size=NS):
    hdr = struct.pack(">IIbBHH", flink, blink, kind, height, len(recs), 0)
    body = hdr + b"".join(recs)
    offs, o = [], 14
    for r in recs:
        offs.append(o)
        o += len(r)
    offs.append(o)
    assert len(body) + 2 * len(offs) <= size, "node overflow"
    tail = b"".join(struct.pack(">H", x) for x in reversed(offs))
    return body + b"\0" * (size - len(body) - len(tail)) + tail


def btree_header(depth, root, leaf_recs, first, last, max_key, total, free, clump, cmp, attrs, used):
    hr = struct.pack(">HIIIIHHIIHIBBI", depth, root, leaf_recs, first, last, NS, max_key, total, free,
                     0, clump, 0, cmp, attrs) + b"\0" * 64
    assert len(hr) == 106
    user = b"\0" * 128
    map_len = NS - 14 - 106 - 128 - 2 * 4
    bitmap = bytearray(map_len)
    for i in range(used):
        bitmap[i // 8] |= 0x80 >> (i % 8)
    return node_bytes(1, 0, [hr, user, bytes(bitmap)])


def catalog(root, volname, hfsx, mut):
    """Catalog records sorted by key, and the data extents to assign (filled later)."""
    recs = []  # (sortkey, keybytes, data) ; data may be a callable for files
    files = []
    root.cnid = 2
    next_id = [16]

    def visit(n, parent, name):
        if n is not root:
            n.cnid = next_id[0]
            next_id[0] += 1
        if n.kind == "dir":
            recs.append((sort_key(parent, name, hfsx), key(parent, name), ("folder", n)))
            recs.append((sort_key(n.cnid, "", hfsx), key(n.cnid, ""), ("thread", thread_rec(3, parent, name))))
            for c in n.children:
                visit(c, n.cnid, c.name)
        else:
            recs.append((sort_key(parent, name, hfsx), key(parent, name), ("file", n)))
            recs.append((sort_key(n.cnid, "", hfsx), key(n.cnid, ""), ("thread", thread_rec(4, parent, name))))
            files.append(n)

    visit(root, 1, volname)
    recs.sort(key=lambda r: r[0])
    return recs, files, next_id[0]


def hfs(root, volname="Hello", hfsx=True, mut=None):
    mut = mut or {}
    recs, files, next_cnid = catalog(root, volname, hfsx, mut)
    # Leaf packing needs record sizes; file records are fixed size (248).
    def rsize(r):
        kind = r[2][0]
        return len(r[1]) + (88 if kind == "folder" else 248 if kind == "file" else len(r[2][1]))
    leaves, cur, used = [], [], 14 + 2
    for r in recs:
        s = rsize(r)
        if used + s + 2 > NS:
            leaves.append(cur)
            cur, used = [], 14 + 2
        cur.append(r)
        used += s + 2
    leaves.append(cur)
    # Index levels: each index record is the first key of a child plus its node number.
    nleaf = len(leaves)
    levels = [[(l[0][1], None) for l in leaves]]  # placeholder; numbering below
    # number nodes: 0 header, 1..nleaf leaves, then index levels bottom-up
    node_no = 1 + nleaf
    index_levels = []
    child_keys = [(l[0][1], 1 + i) for i, l in enumerate(leaves)]
    while len(child_keys) > 1:
        nodes, cur, used = [], [], 14 + 2
        for k, no in child_keys:
            s = len(k) + 4
            if used + s + 2 > NS:
                nodes.append(cur)
                cur, used = [], 14 + 2
            cur.append((k, no))
            used += s + 2
        nodes.append(cur)
        numbered = [(node_no + i, n) for i, n in enumerate(nodes)]
        node_no += len(nodes)
        index_levels.append(numbered)
        child_keys = [(n[0][0], no) for no, n in numbered]
    depth = 1 + len(index_levels)
    root_node = child_keys[0][1]
    used_nodes = node_no
    total_nodes = used_nodes + mut.get("spare_nodes", 4)
    cat_blocks = -(-total_nodes * NS // BS)

    # Block layout.
    data_blocks = [max(1, -(-len(f.data) // BS)) if f.data else 0 for f in files]
    nblocks_guess = 2 + 1 + cat_blocks + sum(data_blocks) + 16
    bitmap_bytes = -(-nblocks_guess // 8)
    bitmap_blocks = -(-bitmap_bytes // BS)
    total = 1 + bitmap_blocks + 1 + cat_blocks + sum(data_blocks) + 16 + 1
    assert total <= bitmap_blocks * BS * 8
    alloc_start = 1
    ext_start = alloc_start + bitmap_blocks
    cat_start = ext_start + 1
    nxt = cat_start + cat_blocks
    extents = {}
    for f, nb in zip(files, data_blocks):
        extents[id(f)] = [(nxt, nb)] if nb else []
        nxt += nb
    used_blocks = set(range(0, nxt)) | {total - 1}

    # Catalog nodes.
    def rec_bytes(r):
        kind, v = r[2]
        if kind == "folder":
            return r[1] + folder_rec(v, len(v.children))
        if kind == "file":
            ext = mut.get("file_extents", {}).get(v.name, extents[id(v)])
            return r[1] + file_rec(v, ext, mut)
        return r[1] + v
    nodes = [None] * total_nodes
    leaf_records = len(recs)
    for i, l in enumerate(leaves):
        no = 1 + i
        flink = no + 1 if i + 1 < nleaf else 0
        blink = no - 1 if i > 0 else 0
        if i + 1 == nleaf and "leaf_loop" in mut:
            flink = 1
        nodes[no] = node_bytes(-1, 1, [rec_bytes(r) for r in l], flink, blink)
    for h, level in enumerate(index_levels):
        for j, (no, entries) in enumerate(level):
            flink = level[j + 1][0] if j + 1 < len(level) else 0
            blink = level[j - 1][0] if j > 0 else 0
            nodes[no] = node_bytes(0, 2 + h, [k + struct.pack(">I", c) for k, c in entries], flink, blink)
    nodes[0] = btree_header(depth, root_node, leaf_records + mut.get("leaf_records_extra", 0), 1, nleaf,
                            516, total_nodes, total_nodes - used_nodes, cat_blocks * BS,
                            0xBC if hfsx else 0, 6, used_nodes)
    cat = b"".join(n if n else b"\0" * NS for n in nodes)
    ext_tree = btree_header(0, 0, 0, 0, 0, 10, 1, 0, BS, 0, 2, 1)

    # Volume.
    img = bytearray(total * BS)
    bitmap = bytearray(bitmap_blocks * BS)
    for b in used_blocks:
        bitmap[b // 8] |= 0x80 >> (b % 8)
    img[alloc_start * BS:(alloc_start + bitmap_blocks) * BS] = bitmap
    img[ext_start * BS:(ext_start + 1) * BS] = ext_tree
    img[cat_start * BS:cat_start * BS + len(cat)] = cat
    for f in files:
        for s, c in extents[id(f)]:
            img[s * BS:s * BS + len(f.data)] = f.data
    nfiles = len(files)
    nfolders = sum(1 for r in recs if r[2][0] == "folder") - 1
    attrs = 0x100 | mut.get("vol_attr_or", 0)
    sig = mut.get("signature", b"HX" if hfsx else b"H+")
    vh = struct.pack(">2sHIII4I", sig, 5 if hfsx else 4, attrs, 0x31302E30, 0, DATE, DATE, 0, DATE)
    vh += struct.pack(">IIIIIIIIIIQ", nfiles, nfolders, BS, total + mut.get("total_extra", 0),
                      total - len(used_blocks), nxt, 65536, 65536, next_cnid, 1, 1)
    vh += b"\0" * 32
    vh += fork(bitmap_blocks * BS, bitmap_blocks, [(alloc_start, bitmap_blocks)])
    vh += fork(BS, 1, [(ext_start, 1)])
    vh += fork(cat_blocks * BS, cat_blocks, [(cat_start, cat_blocks)])
    vh += fork(0, 0, []) + fork(0, 0, [])
    assert len(vh) == 512
    img[1024:1536] = vh
    img[total * BS - 1024:total * BS - 512] = vh
    return bytes(img)


def crc(b):
    return zlib.crc32(b) & 0xFFFFFFFF


def udif(part, mut=None):
    mut = mut or {}
    assert len(part) % 512 == 0
    sectors = len(part) // 512
    CH = 64  # 32 KiB chunks: several raw and zero chunks even for a small volume
    chunks, data = [], bytearray()
    for s in range(0, sectors, CH):
        cnt = min(CH, sectors - s)
        blob = part[s * 512:(s + cnt) * 512]
        if blob.count(0) == len(blob):
            chunks.append([2, s, cnt, 0, 0])
        else:
            chunks.append([1, s, cnt, len(data), len(blob)])
            data += blob
    for f in mut.get("chunk_edits", []):
        f(chunks)
    chunks.append([0xFFFFFFFF, sectors, 0, len(data), 0])
    mish = b"mish" + struct.pack(">IQQQII", 1, 0, sectors + mut.get("mish_sectors_extra", 0), 0, 0x208, 0)
    mish += b"\0" * 24
    mish += struct.pack(">II", 2, 32) + struct.pack(">I", crc(part)) + b"\0" * 124
    mish += struct.pack(">I", len(chunks))
    for t, s, c, o, l in chunks:
        mish += struct.pack(">IIQQQQ", t, 0, s, c, o, l)
    b64 = base64.b64encode(mish).decode()
    lines = "\n".join("\t\t\t\t" + b64[i:i + 52] for i in range(0, len(b64), 52))
    name = mut.get("part_name", "whole disk (Apple_HFSX : 0)")
    part_xml = f"""\t\t\t<dict>
\t\t\t\t<key>Attributes</key>
\t\t\t\t<string>0x0050</string>
\t\t\t\t<key>CFName</key>
\t\t\t\t<string>{name}</string>
\t\t\t\t<key>Data</key>
\t\t\t\t<data>
{lines}
\t\t\t\t</data>
\t\t\t\t<key>ID</key>
\t\t\t\t<string>-1</string>
\t\t\t\t<key>Name</key>
\t\t\t\t<string>{name}</string>
\t\t\t</dict>
"""
    xml = f"""<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
\t<key>resource-fork</key>
\t<dict>
\t\t<key>blkx</key>
\t\t<array>
{part_xml * mut.get("partitions", 1)}\t\t</array>
\t</dict>
</dict>
</plist>
""".encode()
    xml = mut.get("xml_edit", lambda x: x)(xml)
    data = bytes(data)
    dcrc = crc(data) ^ mut.get("data_crc_xor", 0)
    seg = hashlib.sha256(part).digest()[:16]
    k = b"koly" + struct.pack(">IIIQQQQQII", 4, 512, 1, 0, 0, len(data) + mut.get("data_len_extra", 0), 0, 0, 1, 1)
    k += seg + struct.pack(">II", 2, 32) + struct.pack(">I", dcrc) + b"\0" * 124
    k += struct.pack(">QQ", len(data), len(xml)) + b"\0" * 120
    k += struct.pack(">II", 2, 32) + struct.pack(">I", crc(struct.pack(">I", crc(part)))) + b"\0" * 124
    k += struct.pack(">IQ", 1, sectors + mut.get("koly_sectors_extra", 0)) + b"\0" * 12
    assert len(k) == 512, len(k)
    return data + xml + k


def fat(slices, subtypes=None, align=14, mut=None):
    """Universal file from (cputype, subtype, bytes) in order; 2^align aligned slices."""
    mut = mut or {}
    n = len(slices)
    hdr = struct.pack(">II", 0xCAFEBABE, n)
    off = 1 << align
    table, body, pos = b"", b"", off
    for i, (ct, st, b) in enumerate(slices):
        start = pos + mut.get("offset_delta", {}).get(i, 0)
        size = len(b) + mut.get("size_delta", {}).get(i, 0)
        table += struct.pack(">iiIII", ct, st, start, size, align)
        pad = (-len(b)) % (1 << align)
        body += b + b"\0" * pad
        pos += len(b) + pad
    head = hdr + table
    return head + b"\0" * (off - len(head)) + body


def macho_cpu(b):
    magic, ct, st = struct.unpack_from("<III", b)
    assert magic == 0xFEEDFACF
    return ct, st


def set_subtype(b, st):
    return b[:8] + struct.pack("<I", st) + b[12:]
