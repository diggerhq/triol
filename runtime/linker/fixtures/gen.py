#!/usr/bin/env python3
"""C03 fixture writer: an original, deterministic generator of three thin arm64 Mach-O images.

    /bin/tlink               executable; depends on libtwo (ordinal 1) and libtlink (ordinal 2)
    /usr/lib/libtwo.dylib    dylib; depends on libtlink; exports _two_get (tail-calls _tl_get)
    /usr/lib/libtlink.dylib  dylib; exports _tl_get and _tl_counter; initializer _tl_init

Observable behaviour (AArch64 code is hand-encoded below):
    _tl_init      counter += 1                           (libtlink __mod_init_func)
    _main_init    seen = *(&_tl_counter)                  (tlink __mod_init_func, bound pointer)
    _tl_get(x)    return x + *self_ptr                    (self_ptr is a rebased pointer to counter)
    _two_get(x)   tail call _tl_get through a bound pointer
    main()        return _two_get(seen + 40)              == 42 when every init ran exactly once,
                                                             in dependency order, and fixups are right
Usage: gen.py OUT   writes OUT/<case>/<file> and OUT/manifest.json (sha256 per file).
This file shares no code with runtime/plan/fixtures/gen.py or the Rust crates.
"""
import hashlib
import json
import os
import struct
import sys

PAGE = 0x4000
EXE_BASE = 0x1_0000_0000

MH_MAGIC_64 = 0xFEEDFACF
CPU_ARM64 = 0x0100000C
MH_EXECUTE, MH_DYLIB = 2, 6
MH_NOUNDEFS, MH_DYLDLINK, MH_TWOLEVEL, MH_PIE, MH_NO_REEXP = 0x1, 0x4, 0x80, 0x200000, 0x100000

LC_SYMTAB = 0x2
LC_LOAD_DYLIB, LC_ID_DYLIB, LC_LOAD_DYLINKER = 0xC, 0xD, 0xE
LC_SEGMENT_64 = 0x19
LC_CODE_SIGNATURE = 0x1D
LC_DYLD_INFO_ONLY = 0x80000022
LC_MAIN = 0x80000028
LC_BUILD_VERSION = 0x32
LC_UNKNOWN = 0x99  # not a command the planner knows

S_REGULAR, S_MOD_INIT = 0x0, 0x9
S_ATTR_CODE = 0x80000400  # pure instructions | some instructions


# ---------------------------------------------------------------- AArch64 (A64) encoders
def adrp(rd, pc, target):
    imm = ((target & ~0xFFF) - (pc & ~0xFFF)) >> 12
    assert -(1 << 20) <= imm < (1 << 20)
    imm &= (1 << 21) - 1
    return 0x90000000 | ((imm & 3) << 29) | ((imm >> 2) << 5) | rd


def add_imm(rd, rn, imm):
    assert 0 <= imm < 4096
    return 0x91000000 | (imm << 10) | (rn << 5) | rd


def add_reg(rd, rn, rm):
    return 0x8B000000 | (rm << 16) | (rn << 5) | rd


def ldr(rt, rn, off):
    assert off % 8 == 0 and 0 <= off < 8 * 4096
    return 0xF9400000 | ((off // 8) << 10) | (rn << 5) | rt


def str_(rt, rn, off):
    assert off % 8 == 0 and 0 <= off < 8 * 4096
    return 0xF9000000 | ((off // 8) << 10) | (rn << 5) | rt


def br(rn):
    return 0xD61F0000 | (rn << 5)


RET = 0xD65F03C0


# ---------------------------------------------------------------- byte helpers
def uleb(v):
    out = bytearray()
    while True:
        b = v & 0x7F
        v >>= 7
        out.append(b | (0x80 if v else 0))
        if not v:
            return bytes(out)


def cstr_padded(s, header_len):
    raw = s.encode() + b"\0"
    total = (header_len + len(raw) + 7) & ~7
    return raw + b"\0" * (total - header_len - len(raw))


def name16(s):
    return s.encode().ljust(16, b"\0")


def export_trie(exports):
    """exports: dict name -> offset from the Mach header. Returns trie bytes."""
    # Build a radix tree: node = {"term": offset|None, "edges": [(label, node)]}
    def build(items):
        node = {"term": None, "edges": []}
        rest = []
        for name, off in items:
            if name == "":
                node["term"] = off
            else:
                rest.append((name, off))
        groups = {}
        for name, off in sorted(rest):
            groups.setdefault(name[0], []).append((name, off))
        for _, grp in sorted(groups.items()):
            prefix = os.path.commonprefix([n for n, _ in grp])
            node["edges"].append((prefix, build([(n[len(prefix):], o) for n, o in grp])))
        return node

    if not exports:
        return b""
    root = build(sorted(exports.items()))
    nodes = []

    def walk(n):
        nodes.append(n)
        for _, c in n["edges"]:
            walk(c)

    walk(root)
    offs = [0] * len(nodes)
    while True:  # fixed point: offsets are ULEB-encoded inside the nodes
        blobs = []
        for n in nodes:
            if n["term"] is None:
                b = b"\x00"
            else:
                info = uleb(0) + uleb(n["term"])  # flags 0 = regular
                b = uleb(len(info)) + info
            b += bytes([len(n["edges"])])
            for label, c in n["edges"]:
                b += label.encode() + b"\0" + uleb(offs[nodes.index(c)])
            blobs.append(b)
        new, pos = [], 0
        for b in blobs:
            new.append(pos)
            pos += len(b)
        if new == offs:
            return b"".join(blobs)
        offs = new


def rebase_opcodes(locs):
    """locs: list of (segment index, offset)."""
    out = bytearray([0x10 | 1])  # REBASE_OPCODE_SET_TYPE_IMM pointer
    for seg, off in locs:
        out += bytes([0x20 | seg]) + uleb(off)  # SET_SEGMENT_AND_OFFSET_ULEB
        out += bytes([0x50 | 1])  # DO_REBASE_IMM_TIMES 1
    out.append(0x00)
    return bytes(out)


def bind_opcodes(binds):
    """binds: list of (segment index, offset, ordinal, symbol)."""
    out = bytearray([0x50 | 1])  # BIND_OPCODE_SET_TYPE_IMM pointer
    for seg, off, ordinal, sym in binds:
        assert 0 < ordinal < 16
        out.append(0x10 | ordinal)  # SET_DYLIB_ORDINAL_IMM
        out += bytes([0x40]) + sym.encode() + b"\0"  # SET_SYMBOL_TRAILING_FLAGS_IMM 0
        out += bytes([0x70 | seg]) + uleb(off)  # SET_SEGMENT_AND_OFFSET_ULEB
        out.append(0x90)  # DO_BIND
    out.append(0x00)
    return bytes(out)


# ---------------------------------------------------------------- image writer
def image(kind, base, code, data_slots, inits, rebases, binds, exports, deps, install=None,
          extra_cmds=()):
    """Three or four segments: [__PAGEZERO] __TEXT, __DATA, __LINKEDIT, one page each.

    code: list of (name, fn(sym, pc) -> [u32 words]) laid out from __TEXT+0x1000, 0x20 bytes each.
    data_slots: list of slot names, 8 bytes each, from __DATA+0 after the init pointers.
    inits: list of code names whose address goes into __mod_init_func (first in __DATA).
    rebases: list of (slot, target) where target is a code name or data slot name.
    binds: list of (slot, ordinal, symbol). exports: list of code or slot names (C symbols).
    """
    text_va, data_va, le_va = base, base + PAGE, base + 2 * PAGE
    sym = {}
    pc = text_va + 0x1000
    text = bytearray(PAGE)
    placed = []
    for name, words in code:
        sym[name] = pc
        placed.append((name, pc, words))
        pc += 0x20  # every function fits in eight instructions (checked below)
    assert pc <= text_va + PAGE
    slots = ["init%d" % i for i in range(len(inits))] + list(data_slots)
    for i, s in enumerate(slots):
        sym[s] = data_va + 8 * i
    for name, at, words in placed:
        f = words(sym, at)
        assert len(f) <= 8
        text[at - text_va:at - text_va + 4 * len(f)] = b"".join(struct.pack("<I", w) for w in f)
    data = bytearray(PAGE)
    for i, fn in enumerate(inits):
        struct.pack_into("<Q", data, 8 * i, sym[fn])  # unslid pointer; fixed by rebase
    rebases = [("init%d" % i, fn) for i, fn in enumerate(inits)] + list(rebases)
    for slot, target in rebases:
        struct.pack_into("<Q", data, sym[slot] - data_va, sym[target])
    seg_data = 2 if kind == "exe" else 1
    rebase = rebase_opcodes([(seg_data, sym[s] - data_va) for s, _ in sorted(rebases, key=lambda r: sym[r[0]])])
    bind = bind_opcodes([(seg_data, sym[s] - data_va, o, n) for s, o, n in binds])
    trie = export_trie({"_" + e: sym[e] - base for e in exports})

    def al8(b):
        return b + b"\0" * (-len(b) % 8)

    rebase, bind, trie = al8(rebase), al8(bind), al8(trie)
    le = rebase + bind + trie
    le_off = 2 * PAGE
    info = (le_off, len(rebase), le_off + len(rebase), len(bind), 0, 0, 0, 0,
            le_off + len(rebase) + len(bind), len(trie))

    cmds = []

    def seg(name, va, vmsize, fileoff, filesize, maxp, initp, sects=()):
        body = name16(name) + struct.pack("<QQQQiiII", va, vmsize, fileoff, filesize, maxp, initp,
                                          len(sects), 0)
        for sname, addr, size, ty in sects:
            off = fileoff + (addr - va)
            body += name16(sname) + name16(name) + struct.pack(
                "<QQIIIIIIII", addr, size, off, 3, 0, 0, ty, 0, 0, 0)
        cmds.append(struct.pack("<II", LC_SEGMENT_64, 8 + len(body)) + body)

    code_end = max(at + 4 * len(words(sym, at)) for _, at, words in placed)
    nslots = len(slots)
    if kind == "exe":
        seg("__PAGEZERO", 0, EXE_BASE, 0, 0, 0, 0)
    seg("__TEXT", text_va, PAGE, 0, PAGE, 5, 5,
        [("__text", text_va + 0x1000, code_end - text_va - 0x1000, S_REGULAR | S_ATTR_CODE)])
    dsects = []
    if inits:
        dsects.append(("__mod_init_func", data_va, 8 * len(inits), S_MOD_INIT))
    if data_slots:
        dsects.append(("__data", data_va + 8 * len(inits), 8 * (nslots - len(inits)), S_REGULAR))
    seg("__DATA", data_va, PAGE, PAGE, PAGE, 3, 3, dsects)
    seg("__LINKEDIT", le_va, PAGE, le_off, len(le), 1, 1)
    cmds.append(struct.pack("<II10I", LC_DYLD_INFO_ONLY, 48, *info))
    if kind == "exe":
        cmds.append(struct.pack("<III", LC_LOAD_DYLINKER, 0, 12) + cstr_padded("/usr/lib/dyld", 12))
        cmds.append(struct.pack("<IIQQ", LC_MAIN, 24, sym["main"] - base, 0x10000))
    else:
        cmds.append(struct.pack("<IIIIII", LC_ID_DYLIB, 0, 24, 2, 0x10000, 0x10000)
                    + cstr_padded(install, 24))
    for d in deps:
        cmds.append(struct.pack("<IIIIII", LC_LOAD_DYLIB, 0, 24, 2, 0x10000, 0x10000)
                    + cstr_padded(d, 24))
    cmds.append(struct.pack("<IIIIII", LC_SYMTAB, 24, 0, 0, 0, 0))
    # platform 1 (macOS), minos 14.0, sdk 14.0, no tools
    cmds.append(struct.pack("<IIIIII", LC_BUILD_VERSION, 24, 1, 0x000E0000, 0x000E0000, 0))
    cmds.extend(extra_cmds)
    cmds = [c[0:4] + struct.pack("<I", len(c)) + c[8:] for c in cmds]  # fill in cmdsize
    blob = b"".join(cmds)
    flags = MH_NOUNDEFS | MH_DYLDLINK | MH_TWOLEVEL | (MH_PIE if kind == "exe" else MH_NO_REEXP)
    hdr = struct.pack("<IIIIIIII", MH_MAGIC_64, CPU_ARM64, 0, MH_EXECUTE if kind == "exe" else MH_DYLIB,
                      len(cmds), len(blob), flags, 0)
    assert 32 + len(blob) <= 0x1000
    text[0:32 + len(blob)] = hdr + blob
    return bytes(text) + bytes(data) + le, sym


X0, X8, X9, X16 = 0, 8, 9, 16


def libtlink():
    def tl_init(s, pc):
        c = s["tl_counter"]
        return [adrp(X8, pc, c), ldr(X9, X8, c & 0xFFF), add_imm(X9, X9, 1), str_(X9, X8, c & 0xFFF), RET]

    def tl_get(s, pc):
        p = s["self_ptr"]
        return [adrp(X8, pc, p), ldr(X8, X8, p & 0xFFF), ldr(X9, X8, 0), add_reg(X0, X0, X9), RET]

    return image("dylib", 0, [("tl_init", tl_init), ("tl_get", tl_get)],
                 ["tl_counter", "self_ptr"], ["tl_init"], [("self_ptr", "tl_counter")], [],
                 ["tl_get", "tl_counter"], [], install="/usr/lib/libtlink.dylib")


def libtwo():
    def two_get(s, pc):
        g = s["got_tl_get"]
        return [adrp(X8, pc, g), ldr(X16, X8, g & 0xFFF), br(X16)]

    return image("dylib", 0, [("two_get", two_get)], ["got_tl_get"], [], [],
                 [("got_tl_get", 1, "_tl_get")], ["two_get"], ["/usr/lib/libtlink.dylib"],
                 install="/usr/lib/libtwo.dylib")


def tlink(extra_binds=(), extra_cmds=()):
    def main_init(s, pc):
        g, seen = s["got_counter"], s["seen"]
        assert g & ~0xFFF == seen & ~0xFFF
        return [adrp(X8, pc, g), ldr(X9, X8, g & 0xFFF), ldr(X9, X9, 0), str_(X9, X8, seen & 0xFFF), RET]

    def main(s, pc):
        seen, g = s["seen"], s["got_two_get"]
        return [adrp(X8, pc, seen), ldr(X0, X8, seen & 0xFFF), add_imm(X0, X0, 40),
                ldr(X16, X8, g & 0xFFF), br(X16)]

    slots = ["got_counter", "seen", "got_two_get"] + [s for s, _, _ in extra_binds]
    binds = [("got_counter", 2, "_tl_counter"), ("got_two_get", 1, "_two_get")] + list(extra_binds)
    return image("exe", EXE_BASE, [("main_init", main_init), ("main", main)], slots, ["main_init"],
                 [], binds, [], ["/usr/lib/libtwo.dylib", "/usr/lib/libtlink.dylib"],
                 extra_cmds=extra_cmds)


def signed(blob):
    """Append opaque bytes to the last segment and describe them in header padding."""
    b = bytearray(blob)
    count, size = struct.unpack_from("<II", b, 16)
    segment = b.index(name16("__LINKEDIT")) - 8
    payload = b"opaque signature"
    struct.pack_into("<Q", b, segment + 48, len(b) - 2 * PAGE + len(payload))
    struct.pack_into("<II", b, 16, count + 1, size + 16)
    struct.pack_into("<IIII", b, 32 + size, LC_CODE_SIGNATURE, 16, len(b), len(payload))
    return bytes(b) + payload


def cases():
    lib, _ = libtlink()
    two, _ = libtwo()
    exe, _ = tlink()
    full = {"tlink": exe, "libtwo.dylib": two, "libtlink.dylib": lib}
    out = {"base": full}
    out["missing_library"] = {"tlink": exe, "libtwo.dylib": two}
    out["missing_symbol"] = dict(full, tlink=tlink(extra_binds=[("got_absent", 2, "_tl_absent")])[0])
    out["unknown_command"] = dict(full, tlink=tlink(
        extra_cmds=[struct.pack("<IIII", LC_UNKNOWN, 16, 0, 0)])[0])
    out["signed"] = dict(full, tlink=signed(exe), **{"libtlink.dylib": signed(lib)})
    for name, offset, length in [
        ("signature_before", 0, 0),
        ("signature_past_eof", len(exe), 1),
        ("signature_overlap", 2 * PAGE, 1),
        ("signature_overflow", len(exe), 0xffffffff),
    ]:
        cmd = struct.pack("<IIII", LC_CODE_SIGNATURE, 16, offset, length)
        out[name] = dict(full, tlink=tlink(extra_cmds=[cmd])[0])
    short = struct.pack("<II", LC_CODE_SIGNATURE, 8)
    out["signature_short"] = dict(full, tlink=tlink(extra_cmds=[short])[0])
    return out


def main():
    if len(sys.argv) != 2:
        sys.exit("usage: gen.py OUT")
    root = sys.argv[1]
    manifest = {"v": 0, "cases": {}}
    for case, files in sorted(cases().items()):
        d = os.path.join(root, case)
        os.makedirs(d, exist_ok=True)
        manifest["cases"][case] = {}
        for name, data in sorted(files.items()):
            with open(os.path.join(d, name), "wb") as f:
                f.write(data)
            manifest["cases"][case][name] = hashlib.sha256(data).hexdigest()
    with open(os.path.join(root, "manifest.json"), "w") as f:
        json.dump(manifest, f, indent=1, sort_keys=True)
        f.write("\n")


if __name__ == "__main__":
    main()
