#!/usr/bin/env python3
"""Read and rewrite ICU common-data archives (icudtNNl.dat), standard library only.

  dat.py list FILE                      item names
  dat.py version FILE [--expect-unicode X.Y] [--expect-package icudtNNl] [--deny ITEM]...
                                        version probe: Unicode version from the
                                        property items, package name, denied items
  dat.py roundtrip FILE                 parse and rewrite; must reproduce FILE byte for byte
  dat.py remove FILE OUT ITEM...        write OUT without ITEM (names without the
                                        package prefix, e.g. brkitr/cjdict.dict)

Original Tirol code (R04). Layout facts come from ICU's public data format
(udata.h / ucmndata.h): a data header {headerSize, 0xda 0x27, UDataInfo}, then
for the archive ("CmnD") a table of contents of (nameOffset, dataOffset) pairs.
Exit 0 pass, 1 fail.
"""
import json
import struct
import sys

ALIGN = 16
# Item -> dataFormat that carries the Unicode version as its dataVersion.
# (uprops.icu and pnames are compiled into the library, not the archive.)
UNICODE_ITEMS = {"unames.icu": b"unam", "uemoji.icu": b"Emoj", "ulayout.icu": b"Layo",
                 "nfkc.nrm": b"Nrm2", "uts46.nrm": b"Nrm2"}


class DatError(Exception):
    pass


def header(buf, off=0):
    """Parse one ICU data header at off -> dict(size, endian, format, fmtver, dataver)."""
    if len(buf) < off + 24:
        raise DatError("truncated header")
    hsize = struct.unpack_from("<H", buf, off)[0]
    if buf[off + 2] != 0xDA or buf[off + 3] != 0x27:
        raise DatError(f"bad magic at {off:#x}")
    info_size, _, big, charset, uchar, _ = struct.unpack_from("<HHBBBB", buf, off + 4)
    if big:
        raise DatError("big-endian data is not the arm64 little-endian archive")
    fmt = bytes(buf[off + 12:off + 16])
    return {"size": hsize, "info_size": info_size, "charset": charset, "uchar": uchar,
            "format": fmt, "fmtver": tuple(buf[off + 16:off + 20]),
            "dataver": tuple(buf[off + 20:off + 24])}


def parse(buf):
    """-> (header bytes, [(full name, item bytes)])"""
    h = header(buf)
    if h["format"] != b"CmnD":
        raise DatError(f"not a common-data archive: format {h['format']!r}")
    toc = h["size"]
    (count,) = struct.unpack_from("<I", buf, toc)
    entries = [struct.unpack_from("<II", buf, toc + 4 + 8 * i) for i in range(count)]
    items = []
    for i, (noff, doff) in enumerate(entries):
        end = buf.index(b"\0", toc + noff)
        name = buf[toc + noff:end].decode("ascii")
        start = toc + doff
        stop = toc + entries[i + 1][1] if i + 1 < count else len(buf)
        items.append((name, bytes(buf[start:stop])))
    return bytes(buf[:toc]), items


def pad(n):
    return (-n) % ALIGN


def build(hdr, items):
    """Inverse of parse: same layout icupkg writes (names block, then 16-aligned items)."""
    items = sorted(items, key=lambda it: it[0].encode())
    count = len(items)
    names = b""
    noffs = []
    base = 4 + 8 * count
    for name, _ in items:
        noffs.append(base + len(names))
        names += name.encode("ascii") + b"\0"
    head_len = base + len(names)
    head_len += pad(len(hdr) + head_len)
    body = b""
    doffs = []
    for i, (_, data) in enumerate(items):
        doffs.append(head_len + len(body))
        body += data
        if i + 1 < count:
            body += b"\xaa" * pad(len(hdr) + head_len + len(body))
    toc = struct.pack("<I", count) + b"".join(struct.pack("<II", n, d) for n, d in zip(noffs, doffs))
    out = toc + names
    out += b"\xaa" * (head_len - len(out))  # icupkg pads with 0xaa
    return hdr + out + body


def package(items):
    prefixes = {n.split("/", 1)[0] for n, _ in items}
    if len(prefixes) != 1:
        raise DatError(f"mixed package prefixes {sorted(prefixes)}")
    return prefixes.pop()


def version(buf):
    hdr, items = parse(buf)
    pkg = package(items)
    names = {n.split("/", 1)[1]: d for n, d in items}
    uni = {}
    for item, fmt in UNICODE_ITEMS.items():
        if item not in names:
            raise DatError(f"missing {item}")
        h = header(names[item])
        if h["format"] != fmt:
            raise DatError(f"{item}: format {h['format']!r}, want {fmt!r}")
        uni[item] = "%d.%d" % h["dataver"][:2]
    vals = set(uni.values())
    if len(vals) != 1:
        raise DatError(f"inconsistent Unicode versions {uni}")
    return {"package": pkg, "unicode": vals.pop(), "items": len(items),
            "per_item": uni, "names": sorted(names)}


def main(argv):
    if len(argv) < 2:
        print(__doc__, file=sys.stderr)
        return 2
    cmd, path = argv[0], argv[1]
    with open(path, "rb") as f:
        buf = f.read()
    try:
        if cmd == "list":
            for n, d in parse(buf)[1]:
                print(n, len(d))
            return 0
        if cmd == "roundtrip":
            hdr, items = parse(buf)
            same = build(hdr, items) == buf
            print(json.dumps({"ok": same, "items": len(items)}))
            return 0 if same else 1
        if cmd == "remove":
            out, drop = argv[2], argv[3:]
            hdr, items = parse(buf)
            pkg = package(items)
            want = {f"{pkg}/{d}" for d in drop}
            have = {n for n, _ in items}
            if want - have:
                raise DatError(f"not in archive: {sorted(want - have)}")
            kept = [it for it in items if it[0] not in want]
            data = build(hdr, kept)
            parse(data)
            with open(out, "wb") as f:
                f.write(data)
            print(json.dumps({"ok": True, "removed": sorted(want), "items": len(kept)}))
            return 0
        if cmd == "version":
            opts, deny, i = {}, [], 2
            while i < len(argv):
                if argv[i] == "--deny":
                    deny.append(argv[i + 1])
                else:
                    opts[argv[i]] = argv[i + 1]
                i += 2
            v = version(buf)
            errs = []
            exp = opts.get("--expect-unicode")
            if exp and v["unicode"] != exp:
                errs.append(f"UNICODE_VERSION: data is Unicode {v['unicode']}, expected {exp}")
            exp = opts.get("--expect-package")
            if exp and v["package"] != exp:
                errs.append(f"PACKAGE: data is {v['package']}, expected {exp}")
            for d in deny:
                if d in v["names"]:
                    errs.append(f"DENIED_ITEM: {d} present")
            del v["names"]
            v["ok"], v["errors"] = not errs, errs
            print(json.dumps(v, sort_keys=True))
            return 0 if not errs else 1
    except DatError as e:
        print(json.dumps({"ok": False, "errors": [f"FORMAT: {e}"]}))
        return 1
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
