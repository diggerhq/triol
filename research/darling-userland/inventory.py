#!/usr/bin/env python3
"""List every Mach-O image in a build tree: slices, file type, install name, deps.

Original code (Apache-2.0). Reads only the Mach-O header and load commands.
usage: inventory.py <build-dir> <out.json>
"""
import json, os, struct, sys

MH_MAGIC_64, FAT_MAGIC, FAT_MAGIC_64 = 0xFEEDFACF, 0xCAFEBABE, 0xCAFEBABF
CPU = {0x01000007: "x86_64", 7: "i386", 0x0100000C: "arm64", 0x0200000C: "arm64_32", 18: "ppc"}
FILETYPE = {1: "object", 2: "execute", 6: "dylib", 7: "dylinker", 8: "bundle", 9: "dylib_stub"}
LC_ID_DYLIB, LC_LOAD_DYLIB, LC_LOAD_WEAK_DYLIB, LC_REEXPORT_DYLIB = 0xD, 0xC, 0x80000018, 0x8000001F
LC_ID_DYLINKER = 0xF


def cstr(buf, off):
    end = buf.index(b"\0", off) if b"\0" in buf[off:] else len(buf)
    return buf[off:end].decode("utf-8", "replace")


def thin(buf, base):
    magic, cputype, _sub, filetype, ncmds, _size, _flags = struct.unpack_from("<7I", buf, base)
    if magic != MH_MAGIC_64:
        return None
    s = {"arch": CPU.get(cputype, hex(cputype)), "type": FILETYPE.get(filetype, str(filetype)),
         "id": None, "deps": [], "reexports": []}
    off = base + 32
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<2I", buf, off)
        if cmd in (LC_ID_DYLIB, LC_LOAD_DYLIB, LC_LOAD_WEAK_DYLIB, LC_REEXPORT_DYLIB, LC_ID_DYLINKER):
            (name_off,) = struct.unpack_from("<I", buf, off + 8)
            name = cstr(buf, off + name_off)
            if cmd in (LC_ID_DYLIB, LC_ID_DYLINKER):
                s["id"] = name
            elif cmd == LC_REEXPORT_DYLIB:
                s["reexports"].append(name)
            else:
                s["deps"].append(name)
        off += size
    return s


def parse(path):
    with open(path, "rb") as f:
        head = f.read(8)
        if len(head) < 8:
            return None
        (m_be,) = struct.unpack(">I", head[:4])
        (m_le,) = struct.unpack("<I", head[:4])
        if m_le != MH_MAGIC_64 and m_be not in (FAT_MAGIC, FAT_MAGIC_64):
            return None
        f.seek(0)
        buf = f.read()
    if m_le == MH_MAGIC_64:
        s = thin(buf, 0)
        return [s] if s else None
    (n,) = struct.unpack_from(">I", buf, 4)
    if n > 16:  # Java class files share 0xCAFEBABE
        return None
    out = []
    for i in range(n):
        if m_be == FAT_MAGIC:
            _ct, _st, off, _sz, _al = struct.unpack_from(">5I", buf, 8 + 20 * i)
        else:
            _ct, _st, off, _sz, _al, _r = struct.unpack_from(">2I2QII", buf, 8 + 32 * i)
        s = thin(buf, off)
        if s:
            out.append(s)
    return out or None


def main(root, out):
    images = []
    for d, dirs, files in os.walk(root):
        dirs[:] = [x for x in dirs if x != "CMakeFiles"]
        for fn in files:
            p = os.path.join(d, fn)
            if os.path.islink(p) or not os.path.isfile(p):
                continue
            try:
                slices = parse(p)
            except (struct.error, ValueError):
                slices = None
            if slices and slices[0]["type"] != "object":
                images.append({"path": os.path.relpath(p, root), "size": os.path.getsize(p), "slices": slices})
    images.sort(key=lambda x: x["path"])
    with open(out, "w") as f:
        json.dump({"root": root, "images": images}, f, indent=1)
    arm = [i for i in images if any(s["arch"] == "arm64" for s in i["slices"])]
    print(f"{len(images)} Mach-O images, {len(arm)} with an arm64 slice")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
