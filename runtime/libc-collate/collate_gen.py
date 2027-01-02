#!/usr/bin/env python3
"""Generate Darwin "DARWIN 1.0" LC_COLLATE files for C and en_US.UTF-8 (original, Apache-2.0).

  collate_gen.py --cldr DIR --ucd DIR --out DIR

Writes OUT/C/LC_COLLATE and OUT/en_US.UTF-8/LC_COLLATE, little-endian (the
arm64 target's native order). Inputs come only from the pinned I01 imports:
CLDR 46 `allkeys_CLDR.txt` (root collation, UCA 16.0.0) and UCD 16.0.0
`UnicodeData.txt`, `PropList.txt`, `Blocks.txt`.

en_US.UTF-8 policy (README.md): CLDR root, three forward levels, variable
weighting non-ignorable, no normalization. Each level's distinct non-zero
weights are renumbered densely from 2 (Darwin's wcscoll treats an exhausted
string as weight 1, so no real weight may be 1). Multi-element weights go to
the per-level substitution tables, multi-character entries to the chain
table. Characters with no allkeys entry: Hangul syllables expand to their
jamo; Han, Tangut, Nushu and Khitan get UCA implicit weights; everything else
(unassigned, private use, surrogates) is "undefined" and shares one primary
above all others.
"""
import argparse, os, re, struct, sys

FMT = b"DARWIN 1.0\n\0"
VERSION = b"TIROL CLDR46"      # 12 bytes; Darwin skips this field
WEIGHTS_MAX = 10
STR_LEN = 24
SUBST_BIT = 0x40000000
FORWARD, BACKWARD, POSITION, UNDEFINED = 1, 2, 4, 8
MIN_WEIGHT = 2


class GenError(Exception):
    pass


# ---- inputs -----------------------------------------------------------------

CE_RE = re.compile(r"\[([.*])([0-9A-F]{4})\.([0-9A-F]{4})\.([0-9A-F]{4})\]")


def parse_allkeys(path):
    """{tuple(code points): [(p, s, t), ...]} from allkeys_CLDR.txt."""
    table = {}
    for raw in open(path, encoding="utf-8"):
        line = raw.split("#", 1)[0].strip()
        if not line or line.startswith("@"):
            continue
        key, val = line.split(";", 1)
        cps = tuple(int(x, 16) for x in key.split())
        ces = [(int(p, 16), int(s, 16), int(t, 16)) for _, p, s, t in CE_RE.findall(val)]
        if not cps or not ces:
            raise GenError(f"ALLKEYS_PARSE: {raw.strip()}")
        table[cps] = ces
    return table


def parse_ucd(ucd):
    assigned, first = set(), None
    for line in open(os.path.join(ucd, "UnicodeData.txt"), encoding="utf-8"):
        f = line.split(";")
        cp, name = int(f[0], 16), f[1]
        if name.endswith(", First>"):
            first = cp
        elif name.endswith(", Last>"):
            assigned.update(range(first, cp + 1))
        else:
            assigned.add(cp)
    unified = set()
    for line in open(os.path.join(ucd, "PropList.txt"), encoding="utf-8"):
        line = line.split("#", 1)[0].strip()
        if not line:
            continue
        rng, prop = [x.strip() for x in line.split(";")]
        if prop == "Unified_Ideograph":
            a, _, b = rng.partition("..")
            unified.update(range(int(a, 16), int(b or a, 16) + 1))
    blocks = []
    for line in open(os.path.join(ucd, "Blocks.txt"), encoding="utf-8"):
        line = line.split("#", 1)[0].strip()
        if line:
            rng, name = [x.strip() for x in line.split(";")]
            a, b = rng.split("..")
            blocks.append((int(a, 16), int(b, 16), name))
    return assigned, unified, blocks


def block_of(blocks, cp):
    for a, b, name in blocks:
        if a <= cp <= b:
            return name
    return None


# UCA 16.0.0 section 10.1.3: implicit lead weights by block / property.
IMPLICIT_BLOCKS = {"Tangut": (0xFB00, 0x17000), "Tangut Components": (0xFB00, 0x17000),
                   "Tangut Supplement": (0xFB00, 0x17000), "Nushu": (0xFB01, 0x1B170),
                   "Khitan Small Script": (0xFB02, 0x18B00)}
CORE_HAN = {"CJK Unified Ideographs", "CJK Compatibility Ideographs"}


def implicit_primary(cp, unified, blocks):
    """(AAAA, BBBB) for a code point with no allkeys entry, or None when it
    would fall in the unassigned FBC0 range (left undefined here)."""
    blk = block_of(blocks, cp)
    if blk in IMPLICIT_BLOCKS:
        lead, base = IMPLICIT_BLOCKS[blk]
        return lead, (cp - base) | 0x8000
    if cp in unified:
        lead = 0xFB40 if blk in CORE_HAN else 0xFB80
        return lead + (cp >> 15), (cp & 0x7FFF) | 0x8000
    return None


S_BASE, L_BASE, V_BASE, T_BASE, T_COUNT, N_COUNT = 0xAC00, 0x1100, 0x1161, 0x11A7, 28, 588


def hangul_jamo(cp):
    s = cp - S_BASE
    out = [L_BASE + s // N_COUNT, V_BASE + (s % N_COUNT) // T_COUNT]
    if s % T_COUNT:
        out.append(T_BASE + s % T_COUNT)
    return out


# ---- building ---------------------------------------------------------------

IMPLICIT_LEADS = (0xFB00, 0xFBFF)  # UCA 10.1.3 lead weights


def primary_key(p):
    """Explicit primaries and (lead, trail) implicit pairs on one scale. An
    implicit character is two CEs [lead][trail] that always travel together,
    so one weight ordered by (lead, trail) compares the same way."""
    return p << 16 if isinstance(p, int) else (p[0] << 16) | p[1]


def en_us_entries(allkeys, assigned, unified, blocks):
    """{tuple(cps): [(pkey, s, t), ...]} for every defined entry."""
    ent = {}
    for cps, ces in allkeys.items():
        out, i = [], 0
        while i < len(ces):
            p, s, t = ces[i]
            if IMPLICIT_LEADS[0] <= p <= IMPLICIT_LEADS[1]:
                # Table entries that spell an implicit weight out (U+2F00 KANGXI
                # RADICAL ONE = [.FB40.0020.0004][.CE00.0000.0000]) must land on
                # the same merged key as the computed implicit for U+4E00.
                if i + 1 >= len(ces) or ces[i + 1][1:] != (0, 0) or ces[i + 1][0] < 0x8000:
                    raise GenError(f"IMPLICIT_PAIR: {cps} {ces}")
                out.append((primary_key((p, ces[i + 1][0])), s, t))
                i += 2
                continue
            out.append((primary_key(p) if p else 0, s, t))
            i += 1
        ent[cps] = out
    for cp in sorted(assigned):
        if (cp,) in ent or 0xD800 <= cp <= 0xDFFF:
            continue
        if S_BASE <= cp < S_BASE + 11172:
            ces = []
            for j in hangul_jamo(cp):
                if (j,) not in ent:
                    raise GenError(f"JAMO_MISSING: U+{j:04X}")
                ces += ent[(j,)]
            ent[(cp,)] = ces
            continue
        imp = implicit_primary(cp, unified, blocks)
        if imp:
            ent[(cp,)] = [(primary_key(imp), 0x20, 0x02)]
    return ent


def rank_levels(ent):
    """Dense renumbering of each level's non-zero weights from MIN_WEIGHT."""
    ranks = []
    for lv in range(3):
        vals = sorted({ce[lv] for ces in ent.values() for ce in ces if ce[lv]})
        ranks.append({v: i + MIN_WEIGHT for i, v in enumerate(vals)})
    return ranks


class Builder:
    def __init__(self, ndir, directives):
        self.ndir = ndir
        self.directives = directives
        self.subst = [[] for _ in range(ndir)]
        self.subst_ix = [{} for _ in range(ndir)]

    def weight(self, lv, ws):
        """One stored weight for a level from its list of non-zero weights."""
        if not ws:
            return 0
        if len(ws) == 1:
            return ws[0]
        if len(ws) > STR_LEN - 1:
            raise GenError(f"EXPANSION_TOO_LONG: {len(ws)} weights at level {lv}")
        key = tuple(ws)
        if key not in self.subst_ix[lv]:
            self.subst_ix[lv][key] = len(self.subst[lv])
            self.subst[lv].append(key)
        return SUBST_BIT | self.subst_ix[lv][key]


def pack(ndir, directives, chain_max_len, pri_count, undef_pri, charpri, subst, chains, large):
    def arr(vals, n):
        vals = list(vals)
        if len(vals) > n:
            raise GenError(f"ARRAY_TOO_LONG: {len(vals)} > {n}")
        return vals + [0] * (n - len(vals))

    out = bytearray(FMT + VERSION)
    out += struct.pack("<B10sB", ndir, bytes(arr(directives, WEIGHTS_MAX)), chain_max_len)
    out += struct.pack("<10i", *arr(pri_count, WEIGHTS_MAX))
    out += struct.pack("<iii", 0, len(chains), len(large))
    out += struct.pack("<10i", *arr([len(s) for s in subst], WEIGHTS_MAX))
    out += struct.pack("<10i", *arr(undef_pri, WEIGHTS_MAX))
    for i in range(256):
        out += struct.pack("<10i", *arr(charpri[i], WEIGHTS_MAX))
    for lv in range(ndir):
        for i, ws in enumerate(subst[lv]):
            out += struct.pack("<i24i", SUBST_BIT | i, *arr(ws, STR_LEN))
    for s, pri in chains:
        out += struct.pack("<24i10i", *arr(s, STR_LEN), *arr(pri, WEIGHTS_MAX))
    for cp, pri in large:
        out += struct.pack("<i10i", cp, *arr(pri, WEIGHTS_MAX))
    return bytes(out)


def build_c():
    """C/POSIX: byte order. Darwin never reads this file (C is built in); it
    exists so a loader and the vectors can be checked against byte order."""
    charpri = [[i] for i in range(256)]
    return pack(1, [FORWARD | UNDEFINED], 1, [0x10FFFF], [0], charpri, [[]], [], [])


def build_en_us(allkeys, assigned, unified, blocks):
    ent = en_us_entries(allkeys, assigned, unified, blocks)
    ranks = rank_levels(ent)
    b = Builder(3, [FORWARD] * 3)

    def stored(ces):
        return [b.weight(lv, [ranks[lv][ce[lv]] for ce in ces if ce[lv]]) for lv in range(3)]

    undef = [len(ranks[0]) + MIN_WEIGHT, ranks[1][0x20], ranks[2][0x02]]
    charpri = [stored(ent[(c,)]) if (c,) in ent else list(undef) for c in range(256)]
    chains = sorted((list(k), stored(v)) for k, v in ent.items() if len(k) > 1)
    if any(len(s) > STR_LEN for s, _ in chains):
        raise GenError("CHAIN_TOO_LONG")
    large = [(k[0], stored(v)) for k, v in sorted(ent.items()) if len(k) == 1 and k[0] > 0xFF]
    pri_count = [max(max(r.values()), u) for r, u in zip(ranks, undef)]
    chain_max_len = max((len(s) for s, _ in chains), default=1)
    return pack(3, b.directives, chain_max_len, pri_count, undef, charpri, b.subst, chains, large)


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--cldr", required=True)
    ap.add_argument("--ucd", required=True)
    ap.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    try:
        allkeys = parse_allkeys(os.path.join(a.cldr, "allkeys_CLDR.txt"))
        assigned, unified, blocks = parse_ucd(a.ucd)
        files = {"C": build_c(), "en_US.UTF-8": build_en_us(allkeys, assigned, unified, blocks)}
    except GenError as e:
        print(f"GEN_FAIL {e}", file=sys.stderr)
        return 1
    for name, data in files.items():
        os.makedirs(os.path.join(a.out, name), exist_ok=True)
        with open(os.path.join(a.out, name, "LC_COLLATE"), "wb") as f:
            f.write(data)
        print(f"{name}/LC_COLLATE {len(data)} bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
