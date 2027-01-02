"""Validate every constant CFString record in an arm64 Mach-O object
against vectors/cfstring-layout.json, with expected info words derived from
vectors/upstream-facts.json (pinned CF source).

Input bytes are untrusted: every read is bounds-checked and decoded with
explicit little-endian formats. Exit 0 and 'R03 cfstring: PASS n=<k>' only
if every record is valid and there is at least one.
"""
import json
import struct
import sys

MH_MAGIC_64 = 0xFEEDFACF
CPU_TYPE_ARM64 = 0x0100000C
CPU_SUBTYPE_ARM64E = 2
MH_OBJECT = 1
LC_SEGMENT_64 = 0x19
LC_SYMTAB = 0x2
RELOC_TYPES = {"ARM64_RELOC_UNSIGNED": 0}


class Bad(Exception):
    pass


def u(fmt, buf, off):
    size = struct.calcsize(fmt)
    if off < 0 or off + size > len(buf):
        raise Bad(f"read {fmt} at {off:#x} out of range")
    return struct.unpack_from(fmt, buf, off)


def cstr(buf, off, limit):
    end = buf.find(b"\0", off, limit)
    if end < 0:
        raise Bad("unterminated name")
    return buf[off:end].decode("ascii", "replace")


def parse(buf):
    magic, cpu, sub, ftype, ncmds, sizeofcmds, _flags, _r = u("<IiiIIIII", buf, 0)
    if magic != MH_MAGIC_64:
        raise Bad("not a 64-bit little-endian Mach-O")
    if cpu != CPU_TYPE_ARM64 or (sub & 0xFFFFFF) == CPU_SUBTYPE_ARM64E:
        raise Bad("not thin non-arm64e arm64")
    if ftype != MH_OBJECT:
        raise Bad("only MH_OBJECT inputs are supported")
    if 32 + sizeofcmds > len(buf):
        raise Bad("load commands overrun file")
    sections, symtab, off = [], None, 32
    for _ in range(ncmds):
        cmd, size = u("<II", buf, off)
        if size < 8 or off + size > 32 + sizeofcmds:
            raise Bad("bad load command size")
        if cmd == LC_SEGMENT_64:
            nsects = u("<I", buf, off + 64)[0]
            if 72 + 80 * nsects > size:
                raise Bad("segment sections overrun")
            for i in range(nsects):
                s = off + 72 + 80 * i
                sect = buf[s:s + 16].rstrip(b"\0").decode("ascii", "replace")
                seg = buf[s + 16:s + 32].rstrip(b"\0").decode("ascii", "replace")
                addr, ssize, soff, align, reloff, nreloc, flags = u("<QQIIIII", buf, s + 32)
                sections.append(dict(name=f"{seg},{sect}", addr=addr, size=ssize, off=soff,
                                     align=align, reloff=reloff, nreloc=nreloc, flags=flags))
        elif cmd == LC_SYMTAB:
            symtab = u("<IIII", buf, off + 8)
        off += size
    if symtab is None:
        raise Bad("no LC_SYMTAB")
    symoff, nsyms, stroff, strsize = symtab
    if stroff + strsize > len(buf) or symoff + 16 * nsyms > len(buf):
        raise Bad("symtab overruns file")
    syms = []
    for i in range(nsyms):
        strx, ntype, nsect, _desc, value = u("<IBBHQ", buf, symoff + 16 * i)
        if strx >= strsize:
            raise Bad("symbol name out of range")
        syms.append(dict(name=cstr(buf, stroff + strx, stroff + strsize), type=ntype, sect=nsect, value=value))
    return sections, syms


def relocs(buf, sect):
    out = {}
    for i in range(sect["nreloc"]):
        addr, info = u("<iI", buf, sect["reloff"] + 8 * i)
        if addr < 0:
            raise Bad("scattered relocation in __cfstring")
        rec = dict(symbolnum=info & 0xFFFFFF, pcrel=(info >> 24) & 1, length=(info >> 25) & 3,
                   extern=(info >> 27) & 1, type=(info >> 28) & 0xF)
        if addr in out:
            raise Bad(f"two relocations at {addr:#x}")
        out[addr] = rec
    return out


def expected_info(enc, facts):
    d = enc["derive"]
    tid = facts["runtime_ids"][d["type"]]
    lo, hi = facts["type_id_field"]["lo"], facts["type_id_field"]["hi"]
    if tid >= 1 << (hi - lo + 1):
        raise Bad("type id does not fit its field")
    word = (tid << lo) | facts["init_cfinfo_64"]
    for b in d["bits"]:
        word |= 1 << facts["string_flag_bits"][b]
    word |= facts["string_inline_values"][d["inline"]] << facts["string_inline_field"]["lo"]
    return word


def check(buf, layout, facts):
    sections, syms = parse(buf)
    by_name = {s["name"]: (i + 1, s) for i, s in enumerate(sections)}
    if layout["section"] not in by_name:
        raise Bad("no __cfstring section")
    _, cf = by_name[layout["section"]]
    size = layout["record_size"]
    if cf["size"] == 0 or cf["size"] % size:
        raise Bad(f"__cfstring size {cf['size']} not a multiple of {size}")
    if (1 << cf["align"]) < layout["record_align"]:
        raise Bad("__cfstring under-aligned")
    if cf["off"] + cf["size"] > len(buf):
        raise Bad("__cfstring overruns file")
    encs = {}
    for enc in layout["encodings"]:
        want = int(enc["info"], 16)
        derived = expected_info(enc, facts)
        if want != derived:
            raise Bad(f"vector info {want:#x} for {enc['name']} disagrees with upstream-derived {derived:#x}")
        encs[want] = enc
    lit = facts.get("constant_string_literal_info")
    if lit is not None and lit not in encs:
        raise Bad(f"upstream's own constant-string literal info {lit:#x} matches no vector encoding")
    rel = relocs(buf, cf)
    fields = {f["name"]: f for f in layout["fields"]}
    n = size and cf["size"] // size
    for k in range(n):
        base = k * size
        rec = buf[cf["off"] + base: cf["off"] + base + size]
        where = f"record {k}"
        for f in layout["fields"]:
            if "bytes" in f and rec[f["offset"]:f["offset"] + f["size"]].hex() != f["bytes"]:
                raise Bad(f"{where}: field {f['name']} bytes {rec[f['offset']:f['offset'] + f['size']].hex()} != {f['bytes']}")
        # isa
        fi = fields["isa"]
        r = rel.pop(base + fi["offset"], None)
        if r is None:
            raise Bad(f"{where}: isa has no relocation")
        want = fi["reloc"]
        if r["type"] != RELOC_TYPES[want["type"]] or r["length"] != want["length"] or r["pcrel"] or r["extern"] != int(want["extern"]):
            raise Bad(f"{where}: isa relocation kind {r}")
        if r["symbolnum"] >= len(syms) or syms[r["symbolnum"]]["name"] != want["symbol"]:
            raise Bad(f"{where}: isa does not reference {want['symbol']}")
        info = u("<I", rec, fields["info"]["offset"])[0]
        if info not in encs:
            raise Bad(f"{where}: info word {info:#x} is not a constant-string pattern")
        enc = encs[info]
        length = u("<Q", rec, fields["length"]["offset"])[0]
        fd = fields["data"]
        r = rel.pop(base + fd["offset"], None)
        if r is None:
            raise Bad(f"{where}: data has no relocation")
        if r["type"] != 0 or r["length"] != 3 or r["pcrel"]:
            raise Bad(f"{where}: data relocation kind {r}")
        if r["extern"]:
            if r["symbolnum"] >= len(syms):
                raise Bad(f"{where}: data symbol out of range")
            s = syms[r["symbolnum"]]
            if s["sect"] == 0 or s["sect"] > len(sections):
                raise Bad(f"{where}: data symbol is not defined in a section")
            tsec, target = sections[s["sect"] - 1], s["value"]
        else:
            if r["symbolnum"] == 0 or r["symbolnum"] > len(sections):
                raise Bad(f"{where}: data section out of range")
            tsec = sections[r["symbolnum"] - 1]
            target = u("<Q", rec, fd["offset"])[0]
        if tsec["name"] != enc["data_section"]:
            raise Bad(f"{where}: info {info:#x} expects data in {enc['data_section']}, found {tsec['name']}")
        unit = enc["unit_bytes"]
        start = tsec["off"] + (target - tsec["addr"])
        nbytes = length * unit
        term = bytes.fromhex(enc["terminator"])
        if target < tsec["addr"] or target + nbytes + len(term) > tsec["addr"] + tsec["size"]:
            raise Bad(f"{where}: length {length} overruns {tsec['name']}")
        data = buf[start:start + nbytes]
        if buf[start + nbytes:start + nbytes + len(term)] != term or term in [data[i:i + unit] for i in range(0, nbytes, unit)]:
            raise Bad(f"{where}: length {length} does not end at the first terminator")
        if enc["charset"] == "ascii":
            if any(c >= 0x80 or c == 0 for c in data):
                raise Bad(f"{where}: eight-bit constant holds non-ASCII or NUL bytes")
        else:
            units = struct.unpack(f"<{length}H", data)
            if 0 in units:
                raise Bad(f"{where}: UTF-16 constant holds NUL")
            if all(c < 0x80 for c in units):
                raise Bad(f"{where}: all-ASCII text stored as UTF-16")
    if rel:
        raise Bad(f"unexpected relocations in __cfstring at {sorted(rel)}")
    return n


def main(argv):
    layout = json.load(open(argv[1]))
    facts = json.load(open(argv[2]))
    rc = 0
    for path in argv[3:]:
        with open(path, "rb") as fh:
            buf = fh.read()
        try:
            n = check(buf, layout, facts)
            print(f"R03 cfstring: PASS n={n} {path}")
        except Bad as e:
            print(f"R03 cfstring: REJECT {path}: {e}")
            rc = 1
    return rc


if __name__ == "__main__":
    sys.exit(main(sys.argv))
