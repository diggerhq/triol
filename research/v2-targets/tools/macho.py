#!/usr/bin/env python3
"""Original Mach-O reader for E01 app inventories (stdlib only).

Written from public format facts (Mach-O load command layout, the two-level
namespace library ordinal in n_desc, chained-fixup pointer layouts and the
code-signature superblob layout as documented in LLVM's public MachO.h and
Apple's public cs_blobs.h field descriptions). Every read is bounds-checked;
input bytes are untrusted data.

read(data) -> dict for the arm64 slice of a thin or fat file, or raises
Reject(code, msg). Usage: macho.py FILE -> JSON on stdout.
"""
import json
import plistlib
import struct
import sys

MH_MAGIC_64 = 0xFEEDFACF
FAT_MAGIC, FAT_MAGIC_64 = 0xCAFEBABE, 0xCAFEBABF
CPU_TYPE_ARM64 = 0x0100000C
CPU_TYPE_X86_64 = 0x01000007
CPU_SUBTYPE_MASK = 0x00FFFFFF
FILETYPES = {1: "object", 2: "execute", 6: "dylib", 7: "dylinker", 8: "bundle", 11: "kext"}

LC_REQ_DYLD = 0x80000000
LC_SEGMENT_64 = 0x19
LC_SYMTAB = 0x02
LC_LOAD_DYLIB = 0x0C
LC_ID_DYLIB = 0x0D
LC_LOAD_WEAK_DYLIB = 0x18 | LC_REQ_DYLD
LC_REEXPORT_DYLIB = 0x1F | LC_REQ_DYLD
LC_LAZY_LOAD_DYLIB = 0x20
LC_LOAD_UPWARD_DYLIB = 0x23 | LC_REQ_DYLD
LC_RPATH = 0x1C | LC_REQ_DYLD
LC_CODE_SIGNATURE = 0x1D
LC_VERSION_MIN_MACOSX = 0x24
LC_BUILD_VERSION = 0x32
LC_DYLD_CHAINED_FIXUPS = 0x34 | LC_REQ_DYLD
LC_DYLD_INFO, LC_DYLD_INFO_ONLY = 0x22, 0x22 | LC_REQ_DYLD
LC_ENCRYPTION_INFO_64 = 0x2C
LC_MAIN = 0x28 | LC_REQ_DYLD
DYLIB_CMDS = {LC_LOAD_DYLIB: "load", LC_LOAD_WEAK_DYLIB: "weak", LC_REEXPORT_DYLIB: "reexport",
              LC_LAZY_LOAD_DYLIB: "lazy", LC_LOAD_UPWARD_DYLIB: "upward"}
PLATFORMS = {1: "macos", 2: "ios", 6: "maccatalyst"}

N_STAB, N_TYPE, N_EXT, N_UNDF = 0xE0, 0x0E, 0x01, 0x00
N_WEAK_REF = 0x0040
SELF_ORDINAL, DYNAMIC_LOOKUP_ORDINAL, EXECUTABLE_ORDINAL = 0x00, 0xFE, 0xFF

CS_ADHOC, CS_RUNTIME, CS_LINKER_SIGNED = 0x2, 0x10000, 0x20000


class Reject(Exception):
    def __init__(self, code, msg):
        super().__init__(f"{code}: {msg}")
        self.code = code


class Buf:
    def __init__(self, data, base=0, end=None):
        self.d = data
        self.base = base
        self.end = len(data) if end is None else end

    def need(self, off, n):
        a = self.base + off
        if off < 0 or n < 0 or a + n > self.end:
            raise Reject("MALFORMED", f"read of {n} bytes at {off:#x} past end")
        return a

    def u32(self, off):
        return struct.unpack_from("<I", self.d, self.need(off, 4))[0]

    def u16(self, off):
        return struct.unpack_from("<H", self.d, self.need(off, 2))[0]

    def u8(self, off):
        return self.d[self.need(off, 1)]

    def u64(self, off):
        return struct.unpack_from("<Q", self.d, self.need(off, 8))[0]

    def raw(self, off, n):
        a = self.need(off, n)
        return self.d[a:a + n]

    def cstr(self, off, limit=4096):
        a = self.need(off, 1)
        stop = min(self.end, a + limit)
        z = self.d.find(b"\0", a, stop)
        if z < 0:
            raise Reject("MALFORMED", f"unterminated string at {off:#x}")
        return self.d[a:z].decode("utf-8", "replace")


def ver(v):
    return f"{v >> 16}.{(v >> 8) & 0xFF}.{v & 0xFF}"


def slices(data):
    """[(cputype, cpusubtype, offset, size)] for a thin or fat file."""
    if len(data) < 8:
        raise Reject("NOT_MACHO", "too short")
    be = struct.unpack_from(">I", data, 0)[0]
    if be in (FAT_MAGIC, FAT_MAGIC_64):
        n = struct.unpack_from(">I", data, 4)[0]
        if n > 32:
            raise Reject("MALFORMED", f"fat header claims {n} slices")
        out, p = [], 8
        for _ in range(n):
            if be == FAT_MAGIC:
                if p + 20 > len(data):
                    raise Reject("MALFORMED", "fat arch table past end")
                ct, cs, off, size, _a = struct.unpack_from(">IIIII", data, p)
                p += 20
            else:
                if p + 32 > len(data):
                    raise Reject("MALFORMED", "fat arch table past end")
                ct, cs, off, size, _a, _r = struct.unpack_from(">IIQQII", data, p)
                p += 32
            if off + size > len(data):
                raise Reject("MALFORMED", "fat slice past end")
            out.append((ct, cs & CPU_SUBTYPE_MASK, off, size))
        return out
    if struct.unpack_from("<I", data, 0)[0] == MH_MAGIC_64:
        ct, cs = struct.unpack_from("<II", data, 4)
        return [(ct, cs & CPU_SUBTYPE_MASK, 0, len(data))]
    raise Reject("NOT_MACHO", "no Mach-O magic")


def is_macho(head):
    if len(head) < 8:
        return False
    be = struct.unpack_from(">I", head, 0)[0]
    if be == FAT_MAGIC:
        # Java class files share CAFEBABE; a fat header has a small arch count.
        return 0 < struct.unpack_from(">I", head, 4)[0] <= 32
    return be == FAT_MAGIC_64 or struct.unpack_from("<I", head, 0)[0] == MH_MAGIC_64


def pick_arm64(data):
    sl = slices(data)
    arches = []
    for ct, cs, off, size in sl:
        arches.append({CPU_TYPE_ARM64: "arm64e" if cs == 2 else "arm64", CPU_TYPE_X86_64: "x86_64"}.get(ct, f"cpu{ct:#x}"))
    arm = [s for s in sl if s[0] == CPU_TYPE_ARM64]
    if not arm:
        raise Reject("NO_ARM64", f"no arm64 slice (arches {','.join(arches)})")
    arm.sort(key=lambda s: s[1] == 2)  # prefer plain arm64 over arm64e
    return arm[0], sorted(arches)


def chained_target(raw, text_base):
    """Rebase target of a chained pointer (DYLD_CHAINED_PTR_64*, ARM64E*).
    Returns (vmaddr_or_None, is_bind)."""
    if raw >> 63:  # ARM64E auth
        if (raw >> 62) & 1:
            return None, True
        return text_base + (raw & 0xFFFFFFFF), False
    return raw & 0xFFFFFFFFF, False  # low 36 bits; 64 and ARM64E rebases fit


def parse_signature(b, off, size):
    sig = {"kind": "unsigned", "flags": [], "team_id": None, "identifier": None,
           "entitlements": None, "der_entitlements": False, "cms": False, "certificate_kind": None}
    if size < 12:
        raise Reject("MALFORMED", "code signature too small")
    s = Buf(b.d, b.base + off, b.base + off + size)
    be32 = lambda o: struct.unpack(">I", s.raw(o, 4))[0]
    if be32(0) != 0xFADE0CC0:
        raise Reject("MALFORMED", "code signature is not an embedded superblob")
    count = be32(8)
    if count > 64:
        raise Reject("MALFORMED", f"superblob claims {count} blobs")
    cd_flags = None
    for i in range(count):
        typ, boff = be32(12 + 8 * i), be32(16 + 8 * i)
        magic, blen = be32(boff), be32(boff + 4)
        if typ == 0 and magic == 0xFADE0C02:
            version, cd_flags = be32(boff + 8), be32(boff + 12)
            ident = be32(boff + 20)
            sig["identifier"] = s.cstr(boff + ident, 1024)
            if version >= 0x20200:
                team = be32(boff + 48)
                if team:
                    sig["team_id"] = s.cstr(boff + team, 64)
        elif typ == 5 and magic == 0xFADE7171:
            xml = s.raw(boff + 8, blen - 8)
            try:
                ent = plistlib.loads(xml)
            except Exception as e:
                raise Reject("MALFORMED", f"entitlements plist: {e}")
            sig["entitlements"] = summarize_entitlements(ent)
        elif typ == 7 and magic == 0xFADE7172:
            sig["der_entitlements"] = True
        elif typ == 0x10000 and magic == 0xFADE0B01:
            cms = s.raw(boff + 8, blen - 8)
            if len(cms) > 0:
                sig["cms"] = True
                for marker, kind in ((b"Developer ID Application", "developer-id"),
                                     (b"Apple Development", "development"),
                                     (b"Apple Distribution", "distribution"),
                                     (b"Mac Developer", "development"),
                                     (b"3rd Party Mac Developer Application", "distribution")):
                    if marker in cms:
                        sig["certificate_kind"] = kind
                        break
                else:
                    sig["certificate_kind"] = "other"
    if cd_flags is None:
        raise Reject("MALFORMED", "code signature without a code directory")
    names = [(CS_ADHOC, "adhoc"), (CS_RUNTIME, "runtime"), (CS_LINKER_SIGNED, "linker-signed")]
    sig["flags"] = [n for bit, n in names if cd_flags & bit]
    if sig["cms"]:
        sig["kind"] = sig["certificate_kind"]
    elif cd_flags & CS_LINKER_SIGNED:
        sig["kind"] = "linker-signed"
    elif cd_flags & CS_ADHOC:
        sig["kind"] = "adhoc"
    else:
        sig["kind"] = "no-cms"
    return sig


def summarize_entitlements(ent):
    """Keys with booleans kept as values; other values reduced to their type,
    so team-specific identifiers stay out of the committed summary."""
    if not isinstance(ent, dict):
        return {}
    out = {}
    for k in sorted(ent):
        v = ent[k]
        out[k] = v if isinstance(v, bool) else type(v).__name__
    return out


# Negative library ordinals used by bind opcodes and chained-fixup imports.
SPECIAL_ORDINALS = {-1: "@executable", -2: "@dynamic-lookup", -3: "@weak-lookup"}
MAX_BINDS = 4_000_000


def chained_imports(b, off, size):
    """(name, ordinal, weak) from the LC_DYLD_CHAINED_FIXUPS import table."""
    end = off + size
    b.need(off, size)
    if size < 28:
        raise Reject("MALFORMED", "chained fixups header too small")
    version, _starts, imports_off, symbols_off, count, fmt, sym_fmt = (b.u32(off + 4 * i) for i in range(7))
    if version != 0 or sym_fmt != 0:
        raise Reject("MALFORMED", f"unsupported chained fixups version {version}/{sym_fmt}")
    width = {1: 4, 2: 8, 3: 16}.get(fmt)
    if width is None:
        raise Reject("MALFORMED", f"unknown chained imports format {fmt}")
    if imports_off + count * width > size:
        raise Reject("MALFORMED", "chained import table overruns its blob")
    out = []
    for i in range(count):
        q = off + imports_off + i * width
        if fmt in (1, 2):
            w = b.u32(q)
            lib, weak, name_off = w & 0xFF, (w >> 8) & 1, w >> 9
            if lib >= 0xF0:
                lib -= 0x100
        else:
            w = b.u64(q)
            lib, weak, name_off = w & 0xFFFF, (w >> 16) & 1, w >> 32
            if lib >= 0xFFF0:
                lib -= 0x10000
        pos = off + symbols_off + name_off
        if pos >= end:
            raise Reject("MALFORMED", "chained import name outside its blob")
        out.append((b.cstr(pos, end - pos), lib, bool(weak)))
    return out


def _uleb(b, p, end):
    v = shift = 0
    while True:
        if p >= end or shift > 63:
            raise Reject("MALFORMED", "bad uleb128 in bind opcodes")
        c = b.u8(p)
        p += 1
        v |= (c & 0x7F) << shift
        shift += 7
        if not c & 0x80:
            return v, p


def bind_imports(b, off, size, lazy):
    """(name, ordinal, weak) from a dyld-info bind or lazy-bind opcode stream."""
    if not size:
        return []
    b.need(off, size)
    p, end = off, off + size
    ordv, name, weak, acts, out = 0, None, False, 0, {}
    while p < end:
        c = b.u8(p)
        p += 1
        op, imm = c & 0xF0, c & 0x0F
        if op == 0x00:
            if not lazy:
                break
            continue
        if op == 0x10:
            ordv = imm
        elif op == 0x20:
            ordv, p = _uleb(b, p, end)
        elif op == 0x30:
            ordv = (imm | 0xF0) - 0x100 if imm else 0
        elif op == 0x40:
            name = b.cstr(p, end - p)
            p += len(name.encode()) + 1
            weak = bool(imm & 0x1)
        elif op in (0x50, 0x90, 0xB0):
            pass
        elif op in (0x60, 0x70, 0x80, 0xA0):
            _v, p = _uleb(b, p, end)  # addend is sleb but skips the same way
        elif op == 0xC0:
            _v, p = _uleb(b, p, end)
            _v, p = _uleb(b, p, end)
        else:
            raise Reject("MALFORMED", f"unknown bind opcode {c:#x}")
        if op in (0x90, 0xA0, 0xB0, 0xC0):
            if name is None:
                raise Reject("MALFORMED", "bind before symbol name")
            acts += 1
            if acts > MAX_BINDS:
                raise Reject("MALFORMED", "too many bind actions")
            out.setdefault(name, (name, ordv, weak))
    return list(out.values())


def read(data):
    (ct, cs, off, size), arches = pick_arm64(data)
    b = Buf(data, off, off + size)
    if b.u32(0) != MH_MAGIC_64:
        raise Reject("MALFORMED", "arm64 slice is not MH_MAGIC_64")
    filetype, ncmds, sizeofcmds, flags = b.u32(12), b.u32(16), b.u32(20), b.u32(24)
    if ncmds > 4096 or 32 + sizeofcmds > size:
        raise Reject("MALFORMED", "load commands past end")
    out = {
        "arches": arches,
        "subtype": "arm64e" if cs == 2 else "arm64",
        "filetype": FILETYPES.get(filetype, f"type{filetype}"),
        "dylibs": [], "rpaths": [], "id": None, "platform": None, "minos": None, "sdk": None,
        "encrypted": False, "signature": None,
    }
    segs, sects = [], {}
    symtab = chained = dyld_info = None
    p = 32
    for _ in range(ncmds):
        cmd, csize = b.u32(p), b.u32(p + 4)
        if csize < 8 or p + csize > 32 + sizeofcmds:
            raise Reject("MALFORMED", f"bad load command size at {p:#x}")
        if cmd in DYLIB_CMDS:
            out["dylibs"].append({"name": b.cstr(p + b.u32(p + 8), csize), "kind": DYLIB_CMDS[cmd],
                                  "current": ver(b.u32(p + 16)), "compat": ver(b.u32(p + 20))})
        elif cmd == LC_ID_DYLIB:
            out["id"] = b.cstr(p + b.u32(p + 8), csize)
        elif cmd == LC_RPATH:
            out["rpaths"].append(b.cstr(p + b.u32(p + 8), csize))
        elif cmd == LC_BUILD_VERSION:
            plat = b.u32(p + 8)
            out["platform"] = PLATFORMS.get(plat, f"platform{plat}")
            out["minos"], out["sdk"] = ver(b.u32(p + 12)), ver(b.u32(p + 16))
        elif cmd == LC_VERSION_MIN_MACOSX:
            out["platform"] = "macos"
            out["minos"], out["sdk"] = ver(b.u32(p + 8)), ver(b.u32(p + 12))
        elif cmd == LC_SEGMENT_64:
            segname = b.raw(p + 8, 16).rstrip(b"\0").decode("ascii", "replace")
            vmaddr, vmsize, fileoff, filesize = b.u64(p + 24), b.u64(p + 32), b.u64(p + 40), b.u64(p + 48)
            nsects = b.u32(p + 64)
            segs.append((segname, vmaddr, vmsize, fileoff, filesize))
            for i in range(nsects):
                q = p + 72 + 80 * i
                sname = b.raw(q, 16).rstrip(b"\0").decode("ascii", "replace")
                sects[(segname, sname)] = (b.u64(q + 32), b.u64(q + 40), b.u32(q + 48))
        elif cmd == LC_SYMTAB:
            symtab = (b.u32(p + 8), b.u32(p + 12), b.u32(p + 16), b.u32(p + 20))
        elif cmd == LC_DYLD_CHAINED_FIXUPS:
            chained = (b.u32(p + 8), b.u32(p + 12))
        elif cmd in (LC_DYLD_INFO, LC_DYLD_INFO_ONLY):
            dyld_info = tuple(b.u32(p + 8 + 4 * i) for i in range(10))
        elif cmd == LC_ENCRYPTION_INFO_64:
            out["encrypted"] = b.u32(p + 16) != 0
        elif cmd == LC_CODE_SIGNATURE:
            out["signature"] = parse_signature(b, b.u32(p + 8), b.u32(p + 12))
        p += csize
    if out["encrypted"]:
        raise Reject("ENCRYPTED", "FairPlay-encrypted image (App Store binary)")
    out["fixups"] = "chained" if chained else "opcodes"
    text_base = next((s[1] for s in segs if s[0] == "__TEXT"), 0)

    def vm_to_off(vm):
        for _n, va, vs, fo, fs in segs:
            if va <= vm < va + min(vs, fs):
                return fo + (vm - va)
        return None

    # Imports from the symbol table: undefined externals with their two-level
    # library ordinal (n_desc >> 8).
    imports = []
    if symtab:
        symoff, nsyms, stroff, strsize = symtab
        if nsyms > 2_000_000:
            raise Reject("MALFORMED", "symbol table too large")
        strs = Buf(data, off + stroff, off + stroff + strsize)
        for i in range(nsyms):
            e = symoff + 16 * i
            strx, ntype, desc = b.u32(e), b.u8(e + 4), b.u16(e + 6)
            if ntype & N_STAB or (ntype & N_TYPE) != N_UNDF or not ntype & N_EXT:
                continue
            if b.u64(e + 8) != 0:  # common symbol, not an import
                continue
            name = strs.cstr(strx, 8192)
            ordv = (desc >> 8) & 0xFF
            imports.append((name, ordv, bool(desc & N_WEAK_REF)))
    # A stripped symbol table can omit imports that dyld still binds, so the
    # binding metadata (chained-fixup import table or dyld-info bind opcodes)
    # is read too and unioned by name.
    seen = {n for n, _o, _w in imports}
    extra = []
    if chained:
        extra = chained_imports(b, *chained)
    if dyld_info:
        _r, _rs, bo, bs, _w, _ws, lo, ls, _e, _es = dyld_info
        extra = extra + bind_imports(b, bo, bs, False) + bind_imports(b, lo, ls, True)
    # Preserve binding metadata separately from the union with LC_SYMTAB.
    out["bind_names"] = sorted({name for name, _, _ in extra})
    for name, ordv, weak in extra:
        if name not in seen:
            seen.add(name)
            imports.append((name, ordv, weak))
    dylib_names = [d["name"] for d in out["dylibs"]]
    resolved = []
    for name, ordv, weak in imports:
        if ordv in SPECIAL_ORDINALS:
            lib = SPECIAL_ORDINALS[ordv]
        elif ordv == SELF_ORDINAL:
            lib = "@self"
        elif ordv == DYNAMIC_LOOKUP_ORDINAL:
            lib = "@dynamic-lookup"
        elif ordv == EXECUTABLE_ORDINAL:
            lib = "@executable"
        elif 1 <= ordv <= len(dylib_names):
            lib = dylib_names[ordv - 1]
        else:
            raise Reject("MALFORMED", f"import {name} has library ordinal {ordv} of {len(dylib_names)}")
        resolved.append({"name": name, "lib": lib, "weak": weak})
    out["imports"] = sorted(resolved, key=lambda r: (r["lib"], r["name"]))

    # Objective-C: defined class count and referenced selectors.
    out["objc_defined_classes"] = 0
    for (seg, sect), (addr, ssize, foff) in sects.items():
        if sect == "__objc_classlist":
            out["objc_defined_classes"] += ssize // 8
    selectors = set()
    meth = [(k, v) for k, v in sects.items() if k[1] == "__objc_methname"]
    for (seg, sect), (addr, ssize, foff) in sects.items():
        if sect != "__objc_selrefs":
            continue
        if ssize % 8 or ssize > 64 << 20:
            raise Reject("MALFORMED", "bad __objc_selrefs size")
        for i in range(ssize // 8):
            raw = b.u64(foff + 8 * i)
            if chained:
                tgt, is_bind = chained_target(raw, text_base)
                if is_bind:
                    raise Reject("MALFORMED", "selector reference is a bind")
            else:
                tgt = raw
            fo = None
            for cand in (tgt, tgt + text_base):
                for _k, (ma, ms, mf) in meth:
                    if ma <= cand < ma + ms:
                        fo = mf + (cand - ma)
                        break
                if fo is not None:
                    break
            if fo is None:
                fo = vm_to_off(tgt)
            if fo is None:
                raise Reject("MALFORMED", f"selector ref {i} target {tgt:#x} outside the image")
            selectors.add(b.cstr(fo, 4096))
    out["selectors"] = sorted(selectors)
    return out


def main(argv):
    data = open(argv[1], "rb").read()
    try:
        r = read(data)
    except Reject as e:
        print(json.dumps({"error": e.code, "msg": str(e)}))
        return 2
    json.dump(r, sys.stdout, indent=1)
    print()
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
