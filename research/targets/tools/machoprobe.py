#!/usr/bin/env python3
"""Minimal, original Mach-O reader for A03 target screening (stdlib only).

Reader "probe". It is written from public format facts (Mach-O load command
layout, chained-fixup layout as documented in LLVM/dyld public headers) and
reads bytes field by field with explicit bounds checks. It never casts input
to a host struct. It is one of three readers; the other two are external
tools (llvm-objdump, rabin2) driven by inventory.py.

Usage: machoprobe.py FILE            -> JSON on stdout
Exit 0 on a parsed file, 2 on a rejected/malformed file (JSON error on stdout).
"""
import hashlib
import json
import struct
import sys

MH_MAGIC_64 = 0xFEEDFACF
FAT_MAGICS = {0xCAFEBABE, 0xCAFEBABF, 0xBEBAFECA, 0xBFBAFECA}
CPU_TYPE_ARM64 = 0x0100000C
CPU_SUBTYPE_MASK = 0x00FFFFFF
CPU_SUBTYPE_ARM64E = 2
MH_EXECUTE = 2

LC = {
    0x19: "LC_SEGMENT_64", 0x0C: "LC_LOAD_DYLIB", 0x80000018: "LC_LOAD_WEAK_DYLIB",
    0x8000001F: "LC_REEXPORT_DYLIB", 0x20: "LC_LAZY_LOAD_DYLIB", 0x80000023: "LC_LOAD_UPWARD_DYLIB",
    0x32: "LC_BUILD_VERSION", 0x24: "LC_VERSION_MIN_MACOSX", 0x80000028: "LC_MAIN",
    0x05: "LC_UNIXTHREAD", 0x0E: "LC_LOAD_DYLINKER", 0x1D: "LC_CODE_SIGNATURE",
    0x80000034: "LC_DYLD_CHAINED_FIXUPS", 0x80000033: "LC_DYLD_EXPORTS_TRIE",
    0x80000022: "LC_DYLD_INFO_ONLY", 0x22: "LC_DYLD_INFO", 0x8000001C: "LC_RPATH",
    0x1B: "LC_UUID", 0x2C: "LC_ENCRYPTION_INFO_64", 0x02: "LC_SYMTAB", 0x0B: "LC_DYSYMTAB",
    0x2A: "LC_SOURCE_VERSION", 0x26: "LC_FUNCTION_STARTS", 0x29: "LC_DATA_IN_CODE",
}
DYLIB_CMDS = {0x0C, 0x80000018, 0x8000001F, 0x20, 0x80000023}
SECTION_TYPES = {
    0x09: "S_MOD_INIT_FUNC_POINTERS", 0x0A: "S_MOD_TERM_FUNC_POINTERS",
    0x11: "S_THREAD_LOCAL_REGULAR", 0x12: "S_THREAD_LOCAL_ZEROFILL",
    0x13: "S_THREAD_LOCAL_VARIABLES", 0x14: "S_THREAD_LOCAL_VARIABLE_POINTERS",
    0x15: "S_THREAD_LOCAL_INIT_FUNCTION_POINTERS", 0x16: "S_INIT_FUNC_OFFSETS",
}
PLATFORMS = {1: "macos", 2: "ios", 6: "maccatalyst"}
MAX_CMDS = 4096
MAX_IMPORTS = 1 << 16
MAX_FIXUPS = 1 << 22


class Reject(Exception):
    pass


class Buf:
    def __init__(self, data):
        self.d = data

    def need(self, off, n):
        if off < 0 or n < 0 or off > len(self.d) or n > len(self.d) - off:
            raise Reject(f"out of bounds: offset {off} length {n} file {len(self.d)}")

    def u16(self, off):
        self.need(off, 2)
        return struct.unpack_from("<H", self.d, off)[0]

    def u32(self, off):
        self.need(off, 4)
        return struct.unpack_from("<I", self.d, off)[0]

    def u64(self, off):
        self.need(off, 8)
        return struct.unpack_from("<Q", self.d, off)[0]

    def be32(self, off):
        self.need(off, 4)
        return struct.unpack_from(">I", self.d, off)[0]

    def cstr(self, off, limit):
        self.need(off, 0)
        end = self.d.find(b"\0", off, min(len(self.d), off + limit))
        if end < 0:
            raise Reject(f"unterminated string at {off}")
        return self.d[off:end].decode("utf-8", "replace")

    def fixed(self, off, n):
        self.need(off, n)
        return self.d[off:off + n].split(b"\0", 1)[0].decode("ascii", "replace")


def ver(v):
    return f"{v >> 16}.{(v >> 8) & 0xFF}.{v & 0xFF}"


def parse_chained(b, off, size, segments):
    end = off + size
    b.need(off, size)
    if size < 28:
        raise Reject("chained fixups header too small")
    h = [b.u32(off + 4 * i) for i in range(7)]
    version, starts_off, imports_off, symbols_off, count, imp_fmt, sym_fmt = h
    if version != 0:
        raise Reject(f"unsupported chained fixups version {version}")
    if count > MAX_IMPORTS:
        raise Reject("too many imports")
    if sym_fmt != 0:
        raise Reject("compressed symbol table unsupported")
    widths = {1: 4, 2: 8, 3: 16}
    if imp_fmt not in widths:
        raise Reject(f"unknown imports format {imp_fmt}")
    imports = []
    for i in range(count):
        p = off + imports_off + i * widths[imp_fmt]
        if p + widths[imp_fmt] > end:
            raise Reject("import table overruns fixups blob")
        if imp_fmt in (1, 2):
            w = b.u32(p)
            lib, weak, name_off = w & 0xFF, (w >> 8) & 1, w >> 9
            if lib >= 0xF0:  # special negative ordinals encoded in 8 bits
                lib -= 0x100
        else:
            w = b.u64(p)
            lib, weak, name_off = w & 0xFFFF, (w >> 16) & 1, w >> 32
            if lib >= 0xFFF0:
                lib -= 0x10000
        name_pos = off + symbols_off + name_off
        if name_pos >= end:
            raise Reject("import name outside fixups blob")
        imports.append({"name": b.cstr(name_pos, end - name_pos), "lib_ordinal": lib, "weak": bool(weak)})
    # walk chains
    seg_count = b.u32(off + starts_off)
    if seg_count != len(segments):
        raise Reject(f"chained starts seg_count {seg_count} != {len(segments)} segments")
    rebases = binds = 0
    formats = set()
    for s in range(seg_count):
        so = b.u32(off + starts_off + 4 + 4 * s)
        if so == 0:
            continue
        base = off + starts_off + so
        page_size = b.u16(base + 4)
        fmt = b.u16(base + 6)
        seg_file_off = b.u64(base + 8)
        page_count = b.u16(base + 20)
        formats.add(fmt)
        if fmt not in (2, 6):
            raise Reject(f"pointer format {fmt} unsupported by probe")
        for pg in range(page_count):
            start = b.u16(base + 22 + 2 * pg)
            if start == 0xFFFF:
                continue
            if start & 0x8000:
                raise Reject("multi-start pages unsupported for 64-bit formats")
            p = seg_file_off + pg * page_size + start
            while True:
                if rebases + binds > MAX_FIXUPS:
                    raise Reject("too many fixups")
                v = b.u64(p)
                if v >> 63:
                    binds += 1
                    if (v & 0xFFFFFF) >= count:
                        raise Reject("bind ordinal out of range")
                else:
                    rebases += 1
                nxt = (v >> 51) & 0xFFF
                if nxt == 0:
                    break
                p += nxt * 4
    return {"imports_format": imp_fmt, "pointer_formats": sorted(formats),
            "imports": imports, "bind_count": binds, "rebase_count": rebases}


def uleb(b, p, end):
    v = shift = 0
    while True:
        if p >= end:
            raise Reject("uleb128 past end of opcode stream")
        byte = b.d[p]
        p += 1
        if shift > 63:
            raise Reject("uleb128 too long")
        v |= (byte & 0x7F) << shift
        shift += 7
        if byte < 0x80:
            return v, p


def sleb(b, p, end):
    v = shift = 0
    while True:
        if p >= end:
            raise Reject("sleb128 past end of opcode stream")
        byte = b.d[p]
        p += 1
        if shift > 63:
            raise Reject("sleb128 too long")
        v |= (byte & 0x7F) << shift
        shift += 7
        if byte < 0x80:
            if byte & 0x40:
                v -= 1 << shift
            return v, p


def parse_bind_stream(b, off, size, lazy, nseg):
    """Count bind actions in a classic dyld-info bind stream; return (symbols, actions)."""
    b.need(off, size)
    p, end = off, off + size
    ordinal, name, weak, seg = 0, None, False, None
    syms, actions = {}, 0

    def act(n):
        nonlocal actions
        if name is None or seg is None:
            raise Reject("bind before symbol or segment set")
        if seg >= nseg:
            raise Reject("bind segment index out of range")
        actions += n
        if actions > MAX_FIXUPS:
            raise Reject("too many bind actions")
        syms.setdefault(name, {"name": name, "lib_ordinal": ordinal, "weak": weak})
    while p < end:
        byte = b.d[p]
        p += 1
        op, imm = byte & 0xF0, byte & 0x0F
        if op == 0x00:
            if not lazy:
                break
        elif op == 0x10:
            ordinal = imm
        elif op == 0x20:
            ordinal, p = uleb(b, p, end)
        elif op == 0x30:
            ordinal = (imm | 0xF0) - 0x100 if imm else 0
        elif op == 0x40:
            name = b.cstr(p, end - p)
            p += len(name.encode()) + 1
            weak = bool(imm & 0x1)
        elif op == 0x50:
            pass
        elif op == 0x60:
            _, p = sleb(b, p, end)
        elif op == 0x70:
            seg = imm
            _, p = uleb(b, p, end)
        elif op == 0x80:
            _, p = uleb(b, p, end)
        elif op == 0x90:
            act(1)
        elif op == 0xA0:
            act(1)
            _, p = uleb(b, p, end)
        elif op == 0xB0:
            act(1)
        elif op == 0xC0:
            n, p = uleb(b, p, end)
            _, p = uleb(b, p, end)
            act(n)
        else:
            raise Reject(f"unsupported bind opcode {byte:#x}")
    return list(syms.values()), actions


def parse_rebase_stream(b, off, size, nseg):
    b.need(off, size)
    p, end, count, seg = off, off + size, 0, None

    def add(n):
        nonlocal count
        if seg is None or seg >= nseg:
            raise Reject("rebase segment unset or out of range")
        count += n
        if count > MAX_FIXUPS:
            raise Reject("too many rebases")
    while p < end:
        byte = b.d[p]
        p += 1
        op, imm = byte & 0xF0, byte & 0x0F
        if op == 0x00:
            break
        elif op == 0x10:
            pass
        elif op == 0x20:
            seg = imm
            _, p = uleb(b, p, end)
        elif op == 0x30:
            _, p = uleb(b, p, end)
        elif op == 0x40:
            pass
        elif op == 0x50:
            add(imm)
        elif op == 0x60:
            n, p = uleb(b, p, end)
            add(n)
        elif op == 0x70:
            add(1)
            _, p = uleb(b, p, end)
        elif op == 0x80:
            n, p = uleb(b, p, end)
            _, p = uleb(b, p, end)
            add(n)
        else:
            raise Reject(f"unsupported rebase opcode {byte:#x}")
    return count


def parse_dyld_info(b, fields, nseg):
    r_off, r_sz, b_off, b_sz, w_off, w_sz, l_off, l_sz = fields
    binds, nbind = parse_bind_stream(b, b_off, b_sz, False, nseg) if b_sz else ([], 0)
    lazy, nlazy = parse_bind_stream(b, l_off, l_sz, True, nseg) if l_sz else ([], 0)
    weakb, nweak = parse_bind_stream(b, w_off, w_sz, False, nseg) if w_sz else ([], 0)
    seen, imports = set(), []
    for s in binds + lazy:
        if s["name"] not in seen:
            seen.add(s["name"])
            imports.append(s)
    return {"bind_count": nbind, "lazy_bind_count": nlazy, "weak_bind_count": nweak,
            "rebase_count": parse_rebase_stream(b, r_off, r_sz, nseg) if r_sz else 0,
            "imports": imports}


def parse_signature(b, off, size):
    b.need(off, size)
    if size < 12 or b.be32(off) != 0xFADE0CC0:
        return {"present": True, "kind": "malformed"}
    count = b.be32(off + 8)
    if count > 64:
        raise Reject("signature index too large")
    out = {"present": True, "cms": False, "flags": None, "team_id": None}
    for i in range(count):
        typ, boff = b.be32(off + 12 + 8 * i), b.be32(off + 16 + 8 * i)
        if boff + 8 > size:
            raise Reject("signature blob out of range")
        magic, blen = b.be32(off + boff), b.be32(off + boff + 4)
        if typ == 0 and magic == 0xFADE0C02:
            cd = off + boff
            out["flags"] = b.be32(cd + 12)
            cdver = b.be32(cd + 8)
            if cdver >= 0x20200:
                team_off = b.be32(cd + 48)
                if team_off:
                    out["team_id"] = b.cstr(cd + team_off, blen)
        if typ == 0x10000 and magic == 0xFADE0B01 and blen > 8:
            out["cms"] = True
    f = out["flags"] or 0
    out["adhoc"] = bool(f & 0x2)
    out["linker_signed"] = bool(f & 0x20000)
    out["hardened_runtime"] = bool(f & 0x10000)
    out["kind"] = "developer-signed" if out["cms"] else ("adhoc" if out["adhoc"] else "unknown")
    return out


def probe(data):
    b = Buf(data)
    if len(data) < 4:
        raise Reject("file too small")
    if b.be32(0) in FAT_MAGICS or b.u32(0) in FAT_MAGICS:
        raise Reject("universal (fat) file: not a thin image")
    if b.u32(0) != MH_MAGIC_64:
        raise Reject(f"not a 64-bit little-endian Mach-O (magic {b.u32(0):#x})")
    cputype, cpusub, filetype, ncmds, sizeofcmds, flags = (b.u32(4 * i) for i in range(1, 7))
    if cputype != CPU_TYPE_ARM64:
        raise Reject(f"cputype {cputype:#x} is not arm64")
    if (cpusub & CPU_SUBTYPE_MASK) == CPU_SUBTYPE_ARM64E:
        raise Reject("arm64e image: outside the thin non-arm64e profile")
    if filetype != MH_EXECUTE:
        raise Reject(f"filetype {filetype} is not MH_EXECUTE")
    if ncmds > MAX_CMDS or 32 + sizeofcmds > len(data):
        raise Reject("load commands exceed file")
    res = {"v": 0, "reader": "machoprobe", "sha256": hashlib.sha256(data).hexdigest(), "size": len(data),
           "cputype": "arm64", "cpusubtype": cpusub & CPU_SUBTYPE_MASK, "filetype": "MH_EXECUTE",
           "flags": f"{flags:#x}", "load_commands": [], "segments": [], "special_sections": [],
           "dylibs": [], "rpaths": [], "dylinker": None, "entry": None, "build": None, "uuid": None,
           "encrypted": False, "signature": {"present": False}}
    p, end = 32, 32 + sizeofcmds
    chained = None
    dyld_info = None
    sig = None
    for _ in range(ncmds):
        if p + 8 > end:
            raise Reject("load command header past sizeofcmds")
        cmd, csz = b.u32(p), b.u32(p + 4)
        if csz < 8 or csz % 8 or p + csz > end:
            raise Reject(f"bad load command size {csz} at {p}")
        name = LC.get(cmd, f"{cmd:#x}")
        res["load_commands"].append(name)
        if cmd == 0x19:
            seg = {"name": b.fixed(p + 8, 16), "vmaddr": f"{b.u64(p + 24):#x}", "vmsize": f"{b.u64(p + 32):#x}",
                   "fileoff": b.u64(p + 40), "filesize": b.u64(p + 48),
                   "maxprot": b.u32(p + 56), "initprot": b.u32(p + 60)}
            nsect = b.u32(p + 64)
            if 72 + nsect * 80 > csz:
                raise Reject("sections overrun segment command")
            seg["sections"] = []
            for k in range(nsect):
                sp = p + 72 + 80 * k
                sname, styp = b.fixed(sp, 16), b.u32(sp + 64) & 0xFF
                seg["sections"].append(sname)
                if styp in SECTION_TYPES:
                    res["special_sections"].append({"segment": seg["name"], "section": sname,
                                                    "type": SECTION_TYPES[styp], "size": b.u64(sp + 40)})
            res["segments"].append(seg)
        elif cmd in DYLIB_CMDS:
            res["dylibs"].append({"kind": name, "path": b.cstr(p + b.u32(p + 8), csz),
                                  "current_version": ver(b.u32(p + 16)), "compat_version": ver(b.u32(p + 20))})
        elif cmd == 0x8000001C:
            res["rpaths"].append(b.cstr(p + b.u32(p + 8), csz))
        elif cmd == 0x0E:
            res["dylinker"] = b.cstr(p + b.u32(p + 8), csz)
        elif cmd == 0x80000028:
            res["entry"] = {"kind": "LC_MAIN", "entryoff": f"{b.u64(p + 8):#x}", "stacksize": b.u64(p + 16)}
        elif cmd == 0x05:
            res["entry"] = {"kind": "LC_UNIXTHREAD"}
        elif cmd == 0x32:
            res["build"] = {"platform": PLATFORMS.get(b.u32(p + 8), b.u32(p + 8)),
                            "minos": ver(b.u32(p + 12)), "sdk": ver(b.u32(p + 16))}
        elif cmd == 0x24 and res["build"] is None:
            res["build"] = {"platform": "macos", "minos": ver(b.u32(p + 8)), "sdk": ver(b.u32(p + 12))}
        elif cmd == 0x1B:
            b.need(p + 8, 16)
            res["uuid"] = data[p + 8:p + 24].hex()
        elif cmd == 0x2C:
            res["encrypted"] = b.u32(p + 16) != 0
        elif cmd == 0x80000034:
            chained = (b.u32(p + 8), b.u32(p + 12))
        elif cmd in (0x22, 0x80000022):
            dyld_info = tuple(b.u32(p + 8 + 4 * i) for i in range(8))
        elif cmd == 0x1D:
            sig = (b.u32(p + 8), b.u32(p + 12))
        p += csz
    if res["encrypted"]:
        raise Reject("encrypted image")
    if chained:
        res["chained_fixups"] = parse_chained(b, chained[0], chained[1], res["segments"])
    if chained and dyld_info:
        raise Reject("both chained fixups and classic dyld info present")
    if dyld_info:
        res["dyld_info"] = parse_dyld_info(b, dyld_info, len(res["segments"]))
    if sig:
        res["signature"] = parse_signature(b, sig[0], sig[1])
    return res


def main(argv):
    if len(argv) != 2:
        print(__doc__, file=sys.stderr)
        return 64
    with open(argv[1], "rb") as fh:
        data = fh.read()
    try:
        out = probe(data)
    except Reject as e:
        print(json.dumps({"v": 0, "reader": "machoprobe", "rejected": str(e),
                          "sha256": hashlib.sha256(data).hexdigest()}))
        return 2
    print(json.dumps(out, indent=1, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
