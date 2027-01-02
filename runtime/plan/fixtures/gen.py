#!/usr/bin/env python3
"""Original A12 fixture generator: tiny thin arm64 Mach-O executables and dylibs.

Written for Tirol from public Mach-O layout facts (field widths and constants as
listed in LLVM's BinaryFormat/MachO.h, Apache-2.0 WITH LLVM-exception, used as a
reference only; no code copied). No Apple SDK, linker, dyld or shared cache is
used. Output is deterministic; `vectors/v0.json` pins every SHA-256.

Usage: python3 -I gen.py OUTDIR
Writes OUTDIR/<case>/<file> for every case and OUTDIR/manifest.json.
"""

import hashlib
import json
import os
import struct
import sys

PAGE = 0x4000

MH_MAGIC_64 = 0xFEEDFACF
CPU_TYPE_ARM64 = 0x0100000C
MH_EXECUTE, MH_DYLIB = 2, 6
MH_NOUNDEFS, MH_DYLDLINK, MH_TWOLEVEL, MH_PIE = 0x1, 0x4, 0x80, 0x200000
MH_HAS_TLV_DESCRIPTORS = 0x800000

LC_SEGMENT_64 = 0x19
LC_LOAD_DYLIB = 0xC
LC_ID_DYLIB = 0xD
LC_LOAD_DYLINKER = 0xE
LC_LOAD_WEAK_DYLIB = 0x80000018
LC_DYLD_INFO_ONLY = 0x80000022
LC_MAIN = 0x80000028
LC_BUILD_VERSION = 0x32
LC_DYLD_CHAINED_FIXUPS = 0x80000034
LC_DYLD_EXPORTS_TRIE = 0x80000033

S_REGULAR, S_NON_LAZY, S_LAZY, S_MOD_INIT = 0x0, 0x6, 0x7, 0x9
S_TLV_REGULAR, S_TLV_ZEROFILL, S_TLV_VARIABLES, S_TLV_INIT = 0x11, 0x12, 0x13, 0x15
S_ATTR_PURE_INSTRUCTIONS = 0x80000000
S_ATTR_DEBUG = 0x02000000

# rebase / bind opcodes
REBASE_TYPE_POINTER = 1
BIND_TYPE_POINTER = 1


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


def sleb(v):
    out = bytearray()
    while True:
        b = v & 0x7F
        v >>= 7
        done = (v == 0 and not (b & 0x40)) or (v == -1 and (b & 0x40))
        out.append(b if done else b | 0x80)
        if done:
            return bytes(out)


def pad(b, n):
    return b + b"\0" * ((-len(b)) % n)


def cstr_cmd(cmd, header_words, s):
    """dylib/dylinker style command: header words then a NUL-terminated string, size padded to 8."""
    fixed = 8 + 4 * len(header_words)
    size = fixed + len(s) + 1
    size += (-size) % 8
    raw = struct.pack("<II", cmd, size) + struct.pack("<" + "I" * len(header_words), *header_words) + s.encode()
    return raw + b"\0" * (size - len(raw))


def dylib_cmd(cmd, path):
    # name offset 24, timestamp 2, current 1.0.0, compat 1.0.0
    return cstr_cmd(cmd, [24, 2, 0x10000, 0x10000], path)


def dylinker_cmd(path):
    return cstr_cmd(LC_LOAD_DYLINKER, [12], path)


def name16(s):
    return s.encode().ljust(16, b"\0")


def section(sect, seg, addr, size, off, flags, align=3):
    return struct.pack("<16s16sQQIIIIIIII", name16(sect), name16(seg), addr, size, off, align, 0, 0, flags, 0, 0, 0)


def segment(name, vmaddr, vmsize, fileoff, filesize, maxprot, initprot, sects):
    size = 72 + 80 * len(sects)
    return struct.pack("<II16sQQQQiiII", LC_SEGMENT_64, size, name16(name), vmaddr, vmsize, fileoff, filesize,
                       maxprot, initprot, len(sects), 0) + b"".join(sects)


# ---------------------------------------------------------------- export trie

def build_trie(exports):
    """exports: dict name -> (flags, offset). Returns trie bytes (a real radix trie)."""

    class Node:
        def __init__(self):
            self.term = None
            self.kids = []  # (edge, Node)
            self.off = 0

    def build(names, prefix_len):
        node = Node()
        rest = sorted(names)
        groups = {}
        for n in rest:
            if len(n) == prefix_len:
                node.term = exports[n]
            else:
                groups.setdefault(n[prefix_len], []).append(n)
        for _, grp in sorted(groups.items()):
            # longest common prefix of the group beyond prefix_len
            lcp = grp[0][prefix_len:]
            for g in grp[1:]:
                s = g[prefix_len:]
                i = 0
                while i < min(len(lcp), len(s)) and lcp[i] == s[i]:
                    i += 1
                lcp = lcp[:i]
            node.kids.append((lcp, build(grp, prefix_len + len(lcp))))
        return node

    root = build(list(exports), 0)
    order = []

    def walk(n):
        order.append(n)
        for _, k in n.kids:
            walk(k)

    walk(root)

    def encode(n):
        if n.term is None:
            out = uleb(0)
        else:
            flags, off = n.term
            if flags == 8:
                ordinal, rename = off
                info = uleb(flags) + uleb(ordinal) + rename.encode() + b"\0"
            else:
                info = uleb(flags) + uleb(off)
            out = uleb(len(info)) + info
        out += bytes([len(n.kids)])
        for edge, k in n.kids:
            out += edge.encode() + b"\0" + uleb(k.off)
        return out

    while True:
        pos, changed = 0, False
        for n in order:
            if n.off != pos:
                n.off, changed = pos, True
            pos += len(encode(n))
        if not changed:
            break
    return pad(b"".join(encode(n) for n in order), 8)


# ---------------------------------------------------------------- fixup streams

def rebase_stream(locs):
    """locs: list of (seg_index, seg_offset)."""
    out = bytearray([0x10 | REBASE_TYPE_POINTER])
    for seg, off in locs:
        out += bytes([0x20 | seg]) + uleb(off)
        out += bytes([0x50 | 1])  # DO_REBASE_IMM_TIMES 1
    out.append(0x00)
    return pad(bytes(out), 8)


def bind_stream(binds, lazy=False):
    """binds: list of dicts: seg, off, ordinal, name, weak, addend."""
    out = bytearray()
    cur_addend = 0
    for b in binds:
        if lazy:
            cur_addend = 0  # each lazy entry starts from fresh state
        if not lazy:
            out.append(0x50 | BIND_TYPE_POINTER)
        out += bytes([0x70 | b["seg"]]) + uleb(b["off"])
        o = b["ordinal"]
        if o < 0:
            out.append(0x30 | (o & 0xF))
        elif o < 16:
            out.append(0x10 | o)
        else:
            out += bytes([0x20]) + uleb(o)
        out.append(0x40 | (0x1 if b.get("weak") else 0))
        out += b["name"].encode() + b"\0"
        if b.get("addend", 0) != cur_addend:
            cur_addend = b.get("addend", 0)
            out += bytes([0x60]) + sleb(cur_addend)
        out.append(0x90)  # DO_BIND
        if lazy:
            out.append(0x00)  # lazy entries are separated by DONE
    if not lazy:
        out.append(0x00)
    return pad(bytes(out), 8)


# ---------------------------------------------------------------- chained fixups

DYLD_CHAINED_PTR_64_OFFSET = 6
DYLD_CHAINED_IMPORT = 1


def chained_blob(nsegs, data_seg, data_fileoff, data_seg_vmoff, fixups, imports, data):
    """Encode LC_DYLD_CHAINED_FIXUPS payload and patch chain words into `data`.

    fixups: sorted list of (seg_offset, kind, payload) inside data_seg (one page),
      kind 'rebase' payload=target vm offset, 'bind' payload=(import index, addend).
    imports: list of (lib_ordinal, weak, name).
    data: bytearray of the whole file, patched in place.
    """
    offs = [f[0] for f in fixups]
    for i, (off, kind, payload) in enumerate(fixups):
        nxt = 0 if i + 1 == len(fixups) else (offs[i + 1] - off) // 4
        assert nxt < 4096 and off // PAGE == 0
        if kind == "rebase":
            word = (payload & ((1 << 36) - 1)) | (nxt << 51)
        else:
            idx, addend = payload
            word = idx | ((addend & 0xFF) << 24) | (nxt << 51) | (1 << 63)
        struct.pack_into("<Q", data, data_fileoff + off, word)

    # symbols pool
    pool = bytearray(b"\0")
    imp = bytearray()
    for ordinal, weak, name in imports:
        name_off = len(pool)
        pool += name.encode() + b"\0"
        imp += struct.pack("<I", (ordinal & 0xFF) | ((1 if weak else 0) << 8) | (name_off << 9))

    starts_seg = struct.pack("<IHHQIH", 24, PAGE, DYLD_CHAINED_PTR_64_OFFSET, data_seg_vmoff, 0, 1) + struct.pack("<H", offs[0])
    starts_seg = pad(starts_seg, 4)
    image_hdr_len = 4 + 4 * nsegs
    image_hdr_len += (-image_hdr_len) % 8
    seg_offsets = [0] * nsegs
    seg_offsets[data_seg] = image_hdr_len
    starts_img = pad(struct.pack("<I", nsegs) + struct.pack("<" + "I" * nsegs, *seg_offsets), 8) + starts_seg
    starts_img = pad(starts_img, 8)
    hdr_len = 28
    starts_off = 32
    imports_off = starts_off + len(starts_img)
    symbols_off = imports_off + len(imp)
    hdr = struct.pack("<IIIIIII", 0, starts_off, imports_off, symbols_off, len(imports), DYLD_CHAINED_IMPORT, 0)
    blob = pad(hdr, 8)[:hdr_len] + b"\0" * (starts_off - hdr_len) + starts_img + imp + pool
    return pad(bytes(blob), 8)


# ---------------------------------------------------------------- image builder

# arm64 code words (original; little-endian instruction encodings)
MOV_W0_37 = 0x528004A0  # movz w0, #37
RET = 0xD65F03C0


def image(kind, install=None, deps=(), exports=None, binds=(), lazy_binds=(), rebases_data=(),
          init_ptrs=1, chained=False, extra_cmds=(), entry_off=0x1000, pie=True, twolevel=True,
          extra_seg=None, tlv=None, weak_stream=None, helper=None, eager=False, rtti=None):
    """Build one image. Layout (segment index: name):
    exe: 0 __PAGEZERO, 1 __TEXT, 2 __DATA, 3 __LINKEDIT  (base 0x100000000)
    dylib: 0 __TEXT, 1 __DATA, 2 __LINKEDIT               (base 0)
    __DATA sections: __got (0x000..0x040), __la_symbol_ptr (0x040..0x060),
    __mod_init_func (0x060..0x060+8n), __data (0x100..0x200).
    binds: (slot_name, got_index, ordinal, symbol, weak, addend) where slot is 'got' or 'la'.
    rebases_data: list of (data_off, target_text_off) pointers inside __data.
    twolevel=False leaves MH_TWOLEVEL clear (flat namespace).
    extra_seg: dict(name, vmoff, vmsize, filesize, file_bytes, prot) appends one more segment
    (after __LINKEDIT, so fixup segment indices do not move) whose file range is `file_bytes`
    bytes appended after the linkedit data, with one S_REGULAR debug section covering them.
    tlv (A12-1): dict(offsets, data, bss, flag=True, init_funcs=False). Adds __thread_vars at
    __DATA+0x200 (one 24-byte descriptor {thunk, key 0, offset} per entry of `offsets`; bind
    each thunk with a binds entry of slot 'tlv'), __thread_data at +0x280 holding `data`, and
    __thread_bss (`bss` bytes) at the next 16-byte boundary, both aligned 2^4.
    """
    exe = kind == "exe"
    base = 0x100000000 if exe else 0
    text_vm, data_vm = base, base + PAGE
    text_seg = 1 if exe else 0
    data_seg = text_seg + 1
    nsegs = data_seg + 2
    text_off, data_fileoff = 0, PAGE

    f = bytearray(2 * PAGE)
    # code: __text at 0x1000: each function is movz w0,#37 ; ret
    for i in range(8):
        struct.pack_into("<II", f, 0x1000 + 8 * i, MOV_W0_37, RET)

    rebases = []  # (seg, off, original value)
    fix_chain = []  # for chained: (off, kind, payload)
    # __mod_init_func pointers -> init functions at text 0x1008 + 8*i
    for i in range(init_ptrs):
        off = 0x60 + 8 * i
        target = text_vm + 0x1008 + 8 * i
        struct.pack_into("<Q", f, data_fileoff + off, target)
        rebases.append((data_seg, off))
        fix_chain.append((off, "rebase", target - base))
    for doff, toff in rebases_data:
        struct.pack_into("<Q", f, data_fileoff + 0x100 + doff, text_vm + toff)
        rebases.append((data_seg, 0x100 + doff))
        fix_chain.append((0x100 + doff, "rebase", toff))

    nb, lb, imports = [], [], []
    if tlv:
        for i, o in enumerate(tlv["offsets"]):
            struct.pack_into("<QQ", f, data_fileoff + 0x200 + 24 * i + 8, 0, o)
        f[data_fileoff + 0x280:data_fileoff + 0x280 + len(tlv["data"])] = tlv["data"]
    if helper is not None:
        struct.pack_into("<Q", f, data_fileoff + 0x40, text_vm + helper)
        rebases.append((data_seg, 0x40))
    for slot, idx, ordinal, sym, weak, addend in binds:
        off = {"got": 0x0, "la": 0x40, "tlv": 0x200}[slot] + (24 if slot == "tlv" else 8) * idx
        entry = dict(seg=data_seg, off=off, ordinal=ordinal, name=sym, weak=weak, addend=addend)
        (nb if slot == "got" or eager else lb).append(entry)
        if chained:
            imports.append((ordinal, weak, sym))
            fix_chain.append((off, "bind", (len(imports) - 1, addend)))

    # linkedit
    link = bytearray()
    cmds = []
    link_fileoff = 2 * PAGE

    def add_blob(b):
        off = link_fileoff + len(link)
        link.extend(b)
        return off, len(b)

    exp = build_trie(exports or {})
    if chained:
        fix_chain.sort()
        cf = chained_blob(nsegs, data_seg, data_fileoff, data_vm - base, fix_chain, imports, f)
        cf_off, cf_len = add_blob(cf)
        ex_off, ex_len = add_blob(exp)
    else:
        rb = add_blob(rebase_stream(rebases))
        bd = add_blob(bind_stream(nb))
        lz = add_blob(bind_stream(lb, lazy=True)) if lb else (0, 0)
        wb = add_blob(weak_stream) if weak_stream else (0, 0)
        ex = add_blob(exp)

    link_len = len(link)
    link_vmsize = max(PAGE, (link_len + PAGE - 1) // PAGE * PAGE)

    got_s = section("__got", "__DATA", data_vm, 0x40, data_fileoff, S_NON_LAZY)
    la_s = section("__la_symbol_ptr", "__DATA", data_vm + 0x40, 0x20, data_fileoff + 0x40, S_LAZY)
    init_s = section("__mod_init_func", "__DATA", data_vm + 0x60, 8 * init_ptrs, data_fileoff + 0x60, S_MOD_INIT)
    dat_s = section("__data" if rtti is None else "__const_weak", "__DATA", data_vm + 0x100, 0x100, data_fileoff + 0x100, S_REGULAR)
    text_s = section("__text", "__TEXT", text_vm + 0x1000, 0x40, 0x1000, S_ATTR_PURE_INSTRUCTIONS | 0x400, 2)

    data_sects = [got_s, la_s] + ([init_s] if init_ptrs else []) + [dat_s]
    if tlv:
        nd, bss_at = len(tlv["offsets"]), 0x280 + (len(tlv["data"]) + 15) // 16 * 16
        data_sects += [
            section("__thread_vars", "__DATA", data_vm + 0x200, 24 * nd, data_fileoff + 0x200, S_TLV_VARIABLES),
            section("__thread_data", "__DATA", data_vm + 0x280, len(tlv["data"]), data_fileoff + 0x280,
                    S_TLV_REGULAR, 4),
            section("__thread_bss", "__DATA", data_vm + bss_at, tlv["bss"], 0, S_TLV_ZEROFILL, 4),
        ]
        if tlv.get("init_funcs"):
            data_sects.append(section("__thread_init", "__DATA", data_vm + 0x300, 8, data_fileoff + 0x300,
                                      S_TLV_INIT))
    if exe:
        cmds.append(segment("__PAGEZERO", 0, base, 0, 0, 0, 0, []))
    code = [text_s]
    if rtti is not None:
        assert len(rtti) <= 32 and helper is None
        code.append(section("__const", "__TEXT", text_vm + 0x1080, 32, 0x1080, S_REGULAR))
        f[0x1080:0x1080 + len(rtti)] = rtti
    if helper is not None:
        code.append(section("__stub_helper", "__TEXT", text_vm + 0x1080, 0x10, 0x1080, S_REGULAR, 2))
    cmds.append(segment("__TEXT", text_vm, PAGE, 0, PAGE, 5, 5, code))
    cmds.append(segment("__DATA", data_vm, PAGE, data_fileoff, PAGE, 3, 3, data_sects))
    cmds.append(segment("__LINKEDIT", base + 2 * PAGE, link_vmsize, link_fileoff, link_len, 1, 1, []))
    tail = b""
    if extra_seg:
        x = extra_seg
        tail = bytes((0xA5 + i) & 0xFF for i in range(x["file_bytes"]))
        x_off = link_fileoff + link_len
        x_vm = base + x["vmoff"]
        sect = section("__debug_info", x["name"], x_vm, x["file_bytes"], x_off, S_REGULAR | S_ATTR_DEBUG, 0)
        cmds.append(segment(x["name"], x_vm, x["vmsize"], x_off, x["filesize"], x["prot"], x["prot"], [sect]))
    if not exe:
        cmds.append(dylib_cmd(LC_ID_DYLIB, install))
    if chained:
        cmds.append(struct.pack("<IIII", LC_DYLD_CHAINED_FIXUPS, 16, cf_off, cf_len))
        cmds.append(struct.pack("<IIII", LC_DYLD_EXPORTS_TRIE, 16, ex_off, ex_len))
    else:
        cmds.append(struct.pack("<II" + "I" * 10, LC_DYLD_INFO_ONLY, 48, rb[0], rb[1], bd[0], bd[1], wb[0], wb[1],
                                lz[0], lz[1], ex[0], ex[1]))
    if exe:
        cmds.append(dylinker_cmd("/usr/lib/dyld"))
        cmds.append(struct.pack("<IIQQ", LC_MAIN, 24, entry_off, 0))
    for cmd, path in deps:
        cmds.append(dylib_cmd(cmd, path))
    # macOS 11.0 minimum, no tools
    cmds.append(struct.pack("<IIIIII", LC_BUILD_VERSION, 24, 1, 0x000B0000, 0, 0))
    cmds.extend(extra_cmds)

    flags = MH_DYLDLINK | (MH_TWOLEVEL if twolevel else 0)
    if weak_stream is not None:
        flags |= 0x10000  # MH_BINDS_TO_WEAK
    if exe and pie:
        flags |= MH_PIE
    if tlv and tlv.get("flag", True):
        flags |= MH_HAS_TLV_DESCRIPTORS
    sizeofcmds = sum(len(c) for c in cmds)
    hdr = struct.pack("<IiiIIIII", MH_MAGIC_64, CPU_TYPE_ARM64, 0, MH_EXECUTE if exe else MH_DYLIB,
                      len(cmds), sizeofcmds, flags, 0)
    blob = hdr + b"".join(cmds)
    assert len(blob) <= 0x1000
    f[0:len(blob)] = blob
    return bytes(f) + bytes(link) + tail


LIB = "/usr/lib/libtplan.dylib"
LIB_EXPORTS = {
    "_tp_add": (0x0, 0x1000),      # regular
    "_tp_sub": (0x0, 0x1010),
    "_tp_value": (0x0, 0x4100),    # data
    "_tp_weakdef": (0x4, 0x1018),  # weak definition
}

# executable imports from ordinal 1 (libtplan)
BASE_BINDS = [
    ("got", 0, 1, "_tp_add", False, 0),
    ("got", 1, 1, "_tp_value", False, 8),
    ("got", 2, 1, "_tp_maybe", True, 0),  # weak import, not exported -> 0
    ("la", 0, 1, "_tp_sub", False, 0),
]
EXE_EXPORTS = {"__mh_execute_header": (0x0, 0x0), "_main": (0x0, 0x1000)}


def chained_type_name(obj, slot, target, high=0x80, pointer_format=2):
    """Mark the last rebase in a zero-based dylib as a C++ type name."""
    obj = bytearray(obj)
    header = obj.index(struct.pack("<IHH", 24, PAGE, DYLD_CHAINED_PTR_64_OFFSET), 2 * PAGE)
    struct.pack_into("<H", obj, header + 6, pointer_format)
    at = PAGE + 0x100 + slot
    assert struct.unpack_from("<Q", obj, at)[0] == target
    struct.pack_into("<Q", obj, at, target | high << 36)
    obj = obj.replace(name16("__DATA"), name16("__DATA_CONST"))
    return obj.replace(name16("__const_weak"), name16("__const"))


def lib(**kw):
    a = dict(kind="lib", install=LIB, exports=LIB_EXPORTS, rebases_data=[(0, 0x1000)])
    a.update(kw)
    return image(**a)


def exe(**kw):
    a = dict(kind="exe", deps=[(LC_LOAD_DYLIB, LIB)], exports=EXE_EXPORTS, binds=BASE_BINDS,
             rebases_data=[(0, 0x1000), (8, 0x1010)])
    a.update(kw)
    return image(**a)


def cases():
    """case -> {install path or 'main': bytes}. 'main' is the executable's store path."""
    main = "/bin/tplan"
    c = {}
    c["base"] = {main: exe(), LIB: lib()}
    c["chained"] = {main: exe(chained=True), LIB: lib(chained=True)}
    c["strong_unresolved"] = {main: exe(binds=BASE_BINDS + [("got", 3, 1, "_tp_absent", False, 0)]), LIB: lib()}
    c["missing_dylib"] = {main: exe(deps=[(LC_LOAD_DYLIB, LIB), (LC_LOAD_DYLIB, "/usr/lib/libabsent.dylib")]),
                          LIB: lib()}
    c["weak_dylib_absent"] = {
        main: exe(deps=[(LC_LOAD_DYLIB, LIB), (LC_LOAD_WEAK_DYLIB, "/usr/lib/libabsent.dylib")],
                  binds=BASE_BINDS + [("got", 3, 2, "_ab_fn", True, 0)]),
        LIB: lib()}
    libb = "/usr/lib/libtcycle.dylib"
    c["cycle"] = {main: exe(),
                  LIB: lib(deps=[(LC_LOAD_DYLIB, libb)]),
                  libb: image(kind="lib", install=libb, deps=[(LC_LOAD_DYLIB, LIB)], exports={"_cy": (0, 0x1000)})}
    # a bind past the end of __DATA (segment vmsize is 0x4000)
    c["bind_out_of_bounds"] = {main: exe(binds=BASE_BINDS + [("got", 0x800, 1, "_tp_add", False, 0)]), LIB: lib()}
    # a rebase whose location is inside __TEXT (not writable): emitted via raw override below
    c["rebase_into_text"] = {main: exe(), LIB: lib()}
    c["rpath_dep"] = {main: exe(deps=[(LC_LOAD_DYLIB, "@rpath/libtplan.dylib")]), LIB: lib()}
    c["flat_lookup"] = {main: exe(binds=BASE_BINDS + [("got", 3, -2, "_tp_add", False, 0)]), LIB: lib()}
    # F08-1: a file-only segment (vmsize 0, prot ---, like Go's __DWARF) at the same vmaddr as
    # __LINKEDIT, whose section addresses run past it; it is checked against the file only.
    dwarf = dict(name="__DWARF", vmoff=2 * PAGE, vmsize=0, filesize=0x100, file_bytes=0x100, prot=0)
    c["file_only_segment"] = {main: exe(extra_seg=dwarf), LIB: lib()}
    # negative: same segment, but its file range runs 0x100 bytes past the end of the file
    c["file_only_past_eof"] = {main: exe(extra_seg=dict(dwarf, filesize=0x200)), LIB: lib()}
    # negative: vmsize 0 with file bytes and r-- access claims a mapping with no VM range;
    # its vmaddr lies inside __DATA
    c["vmsize0_mapped"] = {main: exe(extra_seg=dict(dwarf, vmoff=PAGE + 0x800, prot=1)), LIB: lib()}
    # F08-1: flat namespace (no MH_TWOLEVEL). Ordinal 1 names libtplan, but `_main` and `_tp_add`
    # are found in the executable, which is first in load order: a two-level plan would fail on
    # `_main` and bind `_tp_add` to the dylib, a reversed search would also pick the dylib.
    c["flat_namespace"] = {main: exe(twolevel=False, binds=BASE_BINDS + [("got", 3, 1, "_main", False, 0)],
                                     exports=dict(EXE_EXPORTS, _tp_add=(0x0, 0x1010))),
                           LIB: lib()}
    c["flat_unresolved"] = {main: exe(twolevel=False, binds=BASE_BINDS + [("got", 3, 1, "_tp_absent", False, 0)]),
                            LIB: lib()}
    c["flat_weak_lookup"] = {main: exe(twolevel=False, binds=BASE_BINDS + [("got", 3, -3, "_tp_add", False, 0)]),
                             LIB: lib()}
    # A12-1: thread-local variables. Two descriptors (offsets 0x8 in __thread_data, 0x20 in
    # __thread_bss) bound to __tlv_bootstrap in libtplan; the template's first word is a rebased
    # pointer, so a fixup lands in its initial bytes. Template: 0x10 data + 0x20 zerofill.
    tlib = dict(exports=dict(LIB_EXPORTS, __tlv_bootstrap=(0x0, 0x1020)))
    tdata = struct.pack("<QQ", 0, 0x1122334455667788)
    tv = dict(offsets=[0x8, 0x20], data=tdata, bss=0x20)
    tbinds = [("tlv", 0, 1, "__tlv_bootstrap", False, 0), ("tlv", 1, 1, "__tlv_bootstrap", False, 0)]
    texe = dict(binds=BASE_BINDS + tbinds, tlv=tv, rebases_data=[(0, 0x1000), (8, 0x1010), (0x180, 0x1000)])
    c["tlv"] = {main: exe(**texe), LIB: lib(**tlib)}
    c["tlv_chained"] = {main: exe(chained=True, **texe), LIB: lib(chained=True, **tlib)}
    c["tlv_no_flag"] = {main: exe(**dict(texe, tlv=dict(tv, flag=False))), LIB: lib(**tlib)}
    c["tlv_wrong_thunk"] = {main: exe(**dict(texe, binds=BASE_BINDS + [tbinds[0], ("tlv", 1, 1, "_tp_add", False, 0)])),
                            LIB: lib(**tlib)}
    c["tlv_offset_past_template"] = {main: exe(**dict(texe, tlv=dict(tv, offsets=[0x8, 0x30]))), LIB: lib(**tlib)}
    c["tlv_init_funcs"] = {main: exe(**dict(texe, tlv=dict(tv, init_funcs=True))), LIB: lib(**tlib)}
    # C04 does not export __tlv_bootstrap yet: a library without it leaves the thunks unresolved
    c["tlv_no_bootstrap"] = {main: exe(**texe), LIB: lib()}
    return main, c


def stub_lib(install, names):
    """Test-only stand-in dylib: `install` exporting every name in `names` (all at one
    function). Used to plan a real executable whose dependency is not in the store."""
    return image(kind="lib", install=install, exports={n: (0x0, 0x1000) for n in names},
                 rebases_data=[], init_ptrs=0)


def patch_rebase_into_text(b):
    """Replace the executable's rebase stream with one entry at __TEXT+0x1000 (same length)."""
    b = bytearray(b)
    ncmds = struct.unpack_from("<I", b, 16)[0]
    p = 32
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", b, p)
        if cmd == LC_DYLD_INFO_ONLY:
            off, sz = struct.unpack_from("<II", b, p + 8)
            new = rebase_stream([(1, 0x1000)])
            assert len(new) <= sz
            b[off:off + sz] = new + b"\0" * (sz - len(new))
        p += size
    return bytes(b)


def main():
    if sys.argv[1] == "--stub":
        # gen.py --stub OUTFILE INSTALL NAMES_FILE (one symbol per line)
        _, _, path, install, names = sys.argv
        with open(path, "wb") as fh:
            fh.write(stub_lib(install, open(names).read().split()))
        return
    out = sys.argv[1]
    main_path, cs = cases()
    cs["rebase_into_text"][main_path] = patch_rebase_into_text(cs["rebase_into_text"][main_path])
    manifest = {"v": 0, "generator": "runtime/plan/fixtures/gen.py", "main": main_path, "cases": {}}
    for name, imgs in sorted(cs.items()):
        d = os.path.join(out, name)
        os.makedirs(d, exist_ok=True)
        entries = []
        for path, data in sorted(imgs.items()):
            fn = os.path.basename(path)
            with open(os.path.join(d, fn), "wb") as fh:
                fh.write(data)
            entries.append({"install": path, "file": fn, "sha256": hashlib.sha256(data).hexdigest(),
                            "len": len(data)})
        manifest["cases"][name] = entries
    with open(os.path.join(out, "manifest.json"), "w") as fh:
        json.dump(manifest, fh, indent=1, sort_keys=True)
        fh.write("\n")


if __name__ == "__main__":
    main()
