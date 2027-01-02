#!/usr/bin/env python3
"""L02-1 synthetic images and negative controls. Usage: corpus.py OUT

Reads the clang/ld64.lld corpus that fixtures/build.sh wrote to OUT and adds:

  synth-trie.dylib       minimal dylib whose export trie has every entry kind ld64.lld
                         cannot emit (re-export, renamed re-export, stub-and-resolver,
                         absolute) plus regular, weak and thread-local entries and
                         nested prefixes.
  user.chained64off      user.chained transcoded to DYLD_CHAINED_PTR_64_OFFSET.
  neg-*                  one corruption each (see NEGATIVES); negatives.json lists the
                         error class each must be rejected with.

This is an independent, original Python reading of the public Mach-O layout. It does not
import the Rust crate and is written only to place corruptions and synthetic inputs.
"""
import json
import os
import struct
import sys

LC_SEGMENT_64 = 0x19
LC_ID_DYLIB = 0xD
LC_LOAD_DYLIB = 0xC
LC_DYLD_INFO_ONLY = 0x80000022
LC_DYLD_EXPORTS_TRIE = 0x80000033
LC_DYLD_CHAINED_FIXUPS = 0x80000034


def uleb(v):
    out = bytearray()
    while True:
        b = v & 0x7F
        v >>= 7
        if v:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def read_uleb(b, i):
    v = s = 0
    while True:
        c = b[i]
        i += 1
        v |= (c & 0x7F) << s
        s += 7
        if c < 0x80:
            return v, i


def commands(b):
    ncmds = struct.unpack_from("<I", b, 16)[0]
    at = 32
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", b, at)
        yield cmd, at, size
        at += size


def segments(b):
    segs = []
    for cmd, at, _ in commands(b):
        if cmd == LC_SEGMENT_64:
            vmaddr, vmsize, fileoff, filesize = struct.unpack_from("<QQQQ", b, at + 24)
            segs.append(dict(vmaddr=vmaddr, vmsize=vmsize, fileoff=fileoff, filesize=filesize))
    return segs


def linkedit_cmd(b, which):
    for cmd, at, _ in commands(b):
        if cmd == which:
            return struct.unpack_from("<II", b, at + 8)
    raise SystemExit(f"no load command {which:#x}")


def chained_pointers(b):
    """Yield (file offset, segment index, starts-in-segment file offset) of every chained
    pointer, walking chains the way the public format describes."""
    off, _ = linkedit_cmd(b, LC_DYLD_CHAINED_FIXUPS)
    starts = off + struct.unpack_from("<I", b, off + 4)[0]
    segs = segments(b)
    count = struct.unpack_from("<I", b, starts)[0]
    for i in range(count):
        rel = struct.unpack_from("<I", b, starts + 4 + 4 * i)[0]
        if not rel:
            continue
        sis = starts + rel
        page_size = struct.unpack_from("<H", b, sis + 4)[0]
        npages = struct.unpack_from("<H", b, sis + 20)[0]
        for p in range(npages):
            ps = struct.unpack_from("<H", b, sis + 22 + 2 * p)[0]
            if ps == 0xFFFF:
                continue
            at = segs[i]["fileoff"] + p * page_size + ps
            while True:
                raw = struct.unpack_from("<Q", b, at)[0]
                yield at, i, sis
                nxt = (raw >> 51) & 0xFFF
                if not nxt:
                    break
                at += 4 * nxt


def base_of(b):
    return next(s["vmaddr"] for s in segments(b) if s["fileoff"] == 0 and s["filesize"])


# ---- synthetic dylib with a hand-built export trie -------------------------------


def terminal(flags, *fields):
    body = uleb(flags)
    for f in fields:
        body += f if isinstance(f, bytes) else uleb(f)
    return body


EXPORTS = [
    # name, terminal payload. Flags: kind 0/1/2, 0x04 weak, 0x08 re-export, 0x10 resolver.
    (b"_reg", terminal(0x00, 0x100)),
    (b"_reg2", terminal(0x00, 0x108)),
    (b"_weakdef", terminal(0x04, 0x104)),
    (b"_tlv", terminal(0x01, 0x200)),
    (b"_abs", terminal(0x02, 0x12345678)),
    (b"_reex_same", terminal(0x08, 1, b"\0")),
    (b"_reex_renamed", terminal(0x08, 1, b"_prov_fn\0")),
    (b"_reex_second", terminal(0x08, 2, b"_write\0")),
    (b"_resolved", terminal(0x10, 0x300, 0x310)),
    (b"_weak_resolved", terminal(0x14, 0x320, 0x330)),
]


def build_trie(entries):
    """Radix trie over entries, offsets fixed by iterating to a stable layout."""

    def node(items, depth):
        term = next((t for n, t in items if len(n) == depth), None)
        rest = sorted((n, t) for n, t in items if len(n) > depth)
        kids = []
        while rest:
            first = rest[0][0]
            group = [(n, t) for n, t in rest if n[depth] == first[depth]]
            # Longest common prefix of the group beyond depth.
            end = depth + 1
            while all(len(n) > end and n[end] == first[end] for n, _ in group) and all(
                len(n) > end for n, _ in group
            ):
                end += 1
            kids.append((first[depth:end], node(group, end)))
            rest = [x for x in rest if x not in group]
        return {"term": term, "kids": kids}

    root = node(entries, 0)
    order = []

    def walk(n):
        order.append(n)
        for _, k in n["kids"]:
            walk(k)

    walk(root)
    for n in order:
        n["off"] = 0
    while True:
        out = bytearray()
        for n in order:
            n["new"] = len(out)
            t = n["term"] or b""
            out += uleb(len(t)) + t + bytes([len(n["kids"])])
            for edge, k in n["kids"]:
                out += edge + b"\0" + uleb(k["off"])
        if all(n["new"] == n["off"] for n in order):
            return bytes(out)
        for n in order:
            n["off"] = n["new"]


def dylib_cmd(cmd, name):
    name = name + b"\0"
    size = (24 + len(name) + 7) & ~7
    return struct.pack("<IIIIII", cmd, size, 24, 2, 0x10000, 0x10000) + name.ljust(size - 24, b"\0")


def segment_cmd(name, vmaddr, vmsize, fileoff, filesize, prot):
    return struct.pack("<II16sQQQQIIII", LC_SEGMENT_64, 72, name, vmaddr, vmsize, fileoff, filesize, prot, prot, 0, 0)


def synth_dylib(trie):
    page = 0x4000
    trie_pad = trie + b"\0" * (-len(trie) % 8)
    cmds = [
        segment_cmd(b"__TEXT", 0, page, 0, page, 5),
        segment_cmd(b"__LINKEDIT", page, page, page, len(trie_pad), 1),
        dylib_cmd(LC_ID_DYLIB, b"/usr/lib/libsynth.dylib"),
        dylib_cmd(LC_LOAD_DYLIB, b"/usr/lib/libprov.dylib"),
        dylib_cmd(LC_LOAD_DYLIB, b"/usr/lib/libSystem.B.dylib"),
        struct.pack("<IIII", LC_DYLD_EXPORTS_TRIE, 16, page, len(trie)),
    ]
    body = b"".join(cmds)
    hdr = struct.pack("<IIIIIIII", 0xFEEDFACF, 0x0100000C, 0, 6, len(cmds), len(body), 0x100085, 0)
    img = (hdr + body).ljust(page, b"\0") + trie_pad
    return bytearray(img)


# ---- mutations -------------------------------------------------------------------


def transcode_64_offset(b):
    b = bytearray(b)
    base = base_of(b)
    seen = set()
    for at, _, sis in chained_pointers(b):
        seen.add(sis)
        raw = struct.unpack_from("<Q", b, at)[0]
        if raw >> 63 == 0:
            target = raw & 0xFFFFFFFFF
            raw = (raw & ~0xFFFFFFFFF) | (target - base)
            struct.pack_into("<Q", b, at, raw)
    for sis in seen:
        struct.pack_into("<H", b, sis + 6, 6)
    return b


def first_linked(b):
    """First chained pointer whose next is non-zero."""
    for at, i, sis in chained_pointers(b):
        raw = struct.unpack_from("<Q", b, at)[0]
        if (raw >> 51) & 0xFFF:
            return at, raw, sis
    raise SystemExit("no chain with two links")


def neg_chain_next(b):
    """Set the next field of the first linked chained pointer to 0xfff (jumps past its page)."""
    b = bytearray(b)
    at, raw, _ = first_linked(b)
    # 0xfff * 4 bytes forward: past the end of any 16 KiB page from the chain's start.
    struct.pack_into("<Q", b, at, raw | (0xFFF << 51))
    return b


def neg_chain_reserved(b):
    """Set a reserved bit in the first chained rebase."""
    b = bytearray(b)
    for at, _, _ in chained_pointers(b):
        raw = struct.unpack_from("<Q", b, at)[0]
        if raw >> 63 == 0:
            struct.pack_into("<Q", b, at, raw | (1 << 44))
            return b
    raise SystemExit("no rebase")


def neg_pointer_format(b):
    """Change the first segment's pointer_format to 1 (DYLD_CHAINED_PTR_ARM64E)."""
    b = bytearray(b)
    _, _, sis = first_linked(b)
    struct.pack_into("<H", b, sis + 6, 1)  # DYLD_CHAINED_PTR_ARM64E
    return b


def neg_import_ordinal(b):
    """Set the first chained import naming library 1 to library 200 (out of range)."""
    b = bytearray(b)
    off, _ = linkedit_cmd(b, LC_DYLD_CHAINED_FIXUPS)
    imports = off + struct.unpack_from("<I", b, off + 8)[0]
    count, fmt = struct.unpack_from("<II", b, off + 16)
    assert fmt in (1, 2), fmt
    step = 4 if fmt == 1 else 8
    for k in range(count):
        w = struct.unpack_from("<I", b, imports + step * k)[0]
        if w & 0xFF == 1:
            struct.pack_into("<I", b, imports + step * k, (w & ~0xFF) | 200)
            return b
    raise SystemExit("no import from library 1")


def neg_bind_index(b):
    """Point the first chained bind at an import index past the table."""
    b = bytearray(b)
    off, _ = linkedit_cmd(b, LC_DYLD_CHAINED_FIXUPS)
    count = struct.unpack_from("<I", b, off + 16)[0]
    for at, _, _ in chained_pointers(b):
        raw = struct.unpack_from("<Q", b, at)[0]
        if raw >> 63:
            struct.pack_into("<Q", b, at, (raw & ~0xFFFFFF) | (count + 3))
            return b
    raise SystemExit("no bind")


def neg_opcode_ordinal(b):
    """Change the first BIND_OPCODE_SET_DYLIB_ORDINAL_IMM in the bind stream to 15."""
    b = bytearray(b)
    for cmd, at, _ in commands(b):
        if cmd == LC_DYLD_INFO_ONLY:
            off, size = struct.unpack_from("<II", b, at + 16)
    i, end = off, off + size
    while i < end:
        op = b[i] & 0xF0
        if op == 0x10:
            b[i] = 0x1F
            return b
        i += 1
        if op in (0x20, 0x80, 0xA0):
            _, i = read_uleb(b, i)
        elif op == 0x60:
            _, i = read_uleb(b, i)
        elif op == 0x70:
            _, i = read_uleb(b, i)
        elif op == 0xC0:
            _, i = read_uleb(b, i)
            _, i = read_uleb(b, i)
        elif op == 0x40:
            i = b.index(0, i) + 1
    raise SystemExit("no ordinal opcode")


def synth_neg_reexport():
    """Synthetic trie with a re-export naming dylib ordinal 7 when only 2 are loaded."""
    entries = [(n, t) for n, t in EXPORTS if n != b"_reex_second"]
    entries.append((b"_reex_second", terminal(0x08, 7, b"_write\0")))  # only 2 dylibs
    return synth_dylib(build_trie(entries))


def synth_neg_loop():
    """A child edge pointing back at the root."""
    t = bytearray(build_trie([(b"_a", terminal(0, 0x100))]))
    # root: 00 01 "_a\0" uleb(child); make the child offset 0.
    i = t.index(b"_a\0") + 3
    t[i] = 0
    return synth_dylib(bytes(t))


NEGATIVES = [
    # name, source, mutation, expected error class
    ("neg-chain-next", "user.chained", neg_chain_next, "chain_next_out_of_bounds"),
    ("neg-import-ordinal", "user.chained", neg_import_ordinal, "ordinal_out_of_range"),
    ("neg-bind-index", "user.chained", neg_bind_index, "import_out_of_range"),
    ("neg-opcode-ordinal", "plugin.classic", neg_opcode_ordinal, "ordinal_out_of_range"),
    ("neg-reserved-bits", "user.chained", neg_chain_reserved, "chain_reserved_bits"),
    ("neg-arm64e-format", "user.chained", neg_pointer_format, "unsupported_pointer_format"),
    ("neg-trie-reexport-ordinal", None, synth_neg_reexport, "ordinal_out_of_range"),
    ("neg-trie-loop", None, synth_neg_loop, "trie"),
]


def main():
    out = sys.argv[1]
    with open(os.path.join(out, "synth-trie.dylib"), "wb") as f:
        f.write(synth_dylib(build_trie(EXPORTS)))
    src = open(os.path.join(out, "user.chained"), "rb").read()
    with open(os.path.join(out, "user.chained64off"), "wb") as f:
        f.write(transcode_64_offset(src))
    manifest = []
    for name, source, fn, err in NEGATIVES:
        data = fn(open(os.path.join(out, source), "rb").read()) if source else fn()
        with open(os.path.join(out, name), "wb") as f:
            f.write(data)
        manifest.append({"name": name, "from": source or "synthetic", "mutation": fn.__doc__ and fn.__doc__.strip().splitlines()[0] or fn.__name__, "error": err})
    with open(os.path.join(out, "negatives.json"), "w") as f:
        json.dump(manifest, f, indent=1)


if __name__ == "__main__":
    main()
