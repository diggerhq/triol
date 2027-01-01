#!/usr/bin/env python3
"""L05-5 oracle: compare a reader's answer table with the pinned UCD or POSIX.

  ucd_oracle.py utf8 UCD_DIR DUMP [--name LABEL]   every code point 0..0x10FFFF
  ucd_oracle.py c DUMP [--name LABEL]              the POSIX C locale
  ucd_oracle.py text LOCALE_DIR VECTORS.json KEY   LC_NUMERIC/MONETARY/TIME/MESSAGES

DUMP is the table locale_read.py --dump or host/harness writes: per code
point, runetype, towlower, towupper and wcwidth as four little-endian 32-bit
words. The expected answers are derived here from the UCD files directly,
written separately from the generator (same policy, see README.md, different
code) so a generator bug shows up as a mismatch. Prints `PASS` or every
mismatching code point (first 20 in full) and exits 1.
Original code (Apache-2.0).
"""
import json, os, struct, sys

MAXRUNE = 0x10FFFF
BITS = {"alpha": 0x100, "cntrl": 0x200, "digit": 0x400, "graph": 0x800, "lower": 0x1000,
        "punct": 0x2000, "space": 0x4000, "upper": 0x8000, "xdigit": 0x10000,
        "blank": 0x20000, "print": 0x40000, "ideogram": 0x80000, "special": 0x100000,
        "phonogram": 0x200000}
KNOWN = 0xFF | sum(BITS.values()) | 0xE0000000
HEX = "0123456789ABCDEFabcdef"


def rows(path):
    with open(path, encoding="utf-8") as f:
        for raw in f:
            body = raw.partition("#")[0]
            if body.strip():
                yield [p.strip() for p in body.split(";")]


def cps(field):
    lo, _, hi = field.partition("..")
    return range(int(lo, 16), int(hi or lo, 16) + 1)


class UCD:
    def __init__(self, d):
        self.cat, self.up, self.low = {}, {}, {}
        pending = None
        for r in rows(os.path.join(d, "UnicodeData.txt")):
            cp = int(r[0], 16)
            if r[1].endswith("First>"):
                pending = cp
                continue
            start = pending if (pending is not None and r[1].endswith("Last>")) else cp
            pending = None
            for c in range(start, cp + 1):
                self.cat[c] = r[2]
            if r[12]:
                self.up[cp] = int(r[12], 16)
            if r[13]:
                self.low[cp] = int(r[13], 16)
        want = {"Alphabetic", "Uppercase", "Lowercase", "White_Space", "Ideographic"}
        self.prop = {k: set() for k in want}
        for fn in ("DerivedCoreProperties.txt", "PropList.txt"):
            for r in rows(os.path.join(d, fn)):
                if r[1] in want:
                    self.prop[r[1]].update(cps(r[0]))
        self.wide = set()
        for r in rows(os.path.join(d, "EastAsianWidth.txt")):
            if r[1] in ("W", "F"):
                self.wide.update(cps(r[0]))

    def expect(self, c):
        g = self.cat.get(c, "Cn")
        cls = set()
        if g in ("Cn", "Cs"):
            return cls, self.low.get(c, c), self.up.get(c, c), (0 if c == 0 else -1), 0
        if g in ("Cc", "Zl", "Zp"):
            cls.add("cntrl")
        if c in self.prop["White_Space"] and c not in (0xA0, 0x2007, 0x202F):
            cls.add("space")
            if g == "Zs" or c == 9:
                cls.add("blank")
        if g not in ("Cc", "Zs", "Zl", "Zp"):
            cls.update(("graph", "print"))
        if g == "Zs":
            cls.add("print")
        if c in self.prop["Uppercase"]:
            cls.add("upper")
        if c in self.prop["Lowercase"]:
            cls.add("lower")
        ascii_digit = 0x30 <= c <= 0x39
        if ascii_digit:
            cls.add("digit")
        if not ascii_digit and (c in self.prop["Alphabetic"] or g == "Nd" or
                                c in self.prop["Uppercase"] or c in self.prop["Lowercase"]):
            cls.add("alpha")
        value = 0
        if c < 128 and chr(c) in HEX:
            cls.add("xdigit")
            value = int(chr(c), 16)
        if "graph" in cls and not cls & {"alpha", "digit"}:
            cls.add("punct")
        if c in self.prop["Ideographic"]:
            cls.add("ideogram")
        if c == 0:
            w = 0
        elif "print" not in cls:
            w = -1
        elif (g in ("Mn", "Me", "Cf") and c != 0xAD) or 0x1160 <= c <= 0x11FF or c == 0x200B:
            w = 0
        elif c in self.wide:
            w = 2
        else:
            w = 1
        return cls, self.low.get(c, c), self.up.get(c, c), w, value


def expect_c(c):
    """POSIX XBD 7.3.1 LC_CTYPE for the POSIX locale; nothing outside ASCII."""
    cls = set()
    if c > 127:
        return cls, c, c, (0 if c == 0 else -1), 0
    ch = chr(c)
    if ch.isascii() and ch.isupper():
        cls.update(("upper", "alpha"))
    if ch.isascii() and ch.islower():
        cls.update(("lower", "alpha"))
    if ch in "0123456789":
        cls.add("digit")
    if ch in " \t\n\v\f\r":
        cls.add("space")
    if ch in " \t":
        cls.add("blank")
    if c < 0x20 or c == 0x7F:
        cls.add("cntrl")
    if 0x20 < c < 0x7F:
        cls.add("graph")
    if 0x20 <= c < 0x7F:
        cls.add("print")
    if "graph" in cls and not cls & {"alpha", "digit"}:
        cls.add("punct")
    value = 0
    if ch in HEX:
        cls.add("xdigit")
        value = int(ch, 16)
    low = c + 32 if "upper" in cls else c
    up = c - 32 if "lower" in cls else c
    w = 0 if c == 0 else (1 if "print" in cls else -1)
    return cls, low, up, w, value


def compare(dump_path, expect, name):
    data = open(dump_path, "rb").read()
    if len(data) != 16 * (MAXRUNE + 1):
        print(f"FAIL {name}: dump is {len(data)} bytes, want {16 * (MAXRUNE + 1)}")
        return 1
    bad = 0
    for c, (t, lo, up, w) in enumerate(struct.iter_unpack("<Iiii", data)):
        cls, elo, eup, ew, val = expect(c)
        got = {k for k, b in BITS.items() if t & b}
        errs = []
        if got != cls:
            errs.append(f"classes +{sorted(got - cls)} -{sorted(cls - got)}")
        if t & ~KNOWN & 0xFFFFFFFF:
            errs.append(f"unknown bits {t & ~KNOWN:#x}")
        if "xdigit" in cls and (t & 0xFF) != val:
            errs.append(f"digit value {t & 0xFF} != {val}")
        if lo != elo:
            errs.append(f"towlower U+{lo & 0xFFFFFFFF:04X} != UCD U+{elo:04X}")
        if up != eup:
            errs.append(f"towupper U+{up & 0xFFFFFFFF:04X} != UCD U+{eup:04X}")
        if w != ew:
            errs.append(f"wcwidth {w} != {ew}")
        if errs:
            bad += 1
            if bad <= 20:
                print(f"MISMATCH {name} U+{c:04X}: " + "; ".join(errs))
    if bad:
        print(f"FAIL {name}: {bad} code points differ")
        return 1
    print(f"PASS {name}: 0x110000 code points match")
    return 0


def text(locale_dir, vectors, key):
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    from locale_read import read_text
    want = json.load(open(vectors))[key]
    bad = 0
    for cat, fields in want.items():
        got = read_text(cat, open(os.path.join(locale_dir, cat), "rb").read())
        for k, v in fields.items():
            if got.get(k) != v:
                bad += 1
                print(f"MISMATCH {key} {cat}.{k}: {got.get(k)!r} != {v!r}")
    print(("FAIL" if bad else "PASS") + f" {key}: text categories")
    return 1 if bad else 0


def main(a):
    name = a[a.index("--name") + 1] if "--name" in a else None
    if a[:1] == ["utf8"] and len(a) >= 3:
        u = UCD(a[1])
        return compare(a[2], u.expect, name or a[2])
    if a[:1] == ["c"] and len(a) >= 2:
        return compare(a[1], expect_c, name or a[1])
    if a[:1] == ["text"] and len(a) == 4:
        return text(a[1], a[2], a[3])
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
