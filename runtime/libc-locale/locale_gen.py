#!/usr/bin/env python3
"""L05-5 generator: Darwin on-disk locale files for C and en_US.UTF-8.

  locale_gen.py --ucd DIR --out DIR [--format A|B] [--drop-case CP ...]

Writes OUT/<locale>/LC_{CTYPE,NUMERIC,MONETARY,TIME,MESSAGES} for C and
en_US.UTF-8. LC_CTYPE is the rune file Darwin's loader reads (RuneMagA, the
legacy big-endian layout with 32-bit pointer slots, by default; RuneMagB, the
native little-endian layout, with --format B). Character data for
en_US.UTF-8 comes from the UCD directory (imported through I01, see fetch.py);
the class policy is in README.md. --drop-case is a fault injector for the
negative control: it leaves the named code point's case mappings out.

Original code (Apache-2.0). Format facts were read, not copied, from the
Darwin-carried FreeBSD rune loader (runefile.h, rune.c) and ldpart.c.
"""
import argparse, os, struct, sys

# Class bits (public Darwin <_ctype.h> values, also in FreeBSD <ctype.h>).
A, C, D, G, L, P, S, U = 0x100, 0x200, 0x400, 0x800, 0x1000, 0x2000, 0x4000, 0x8000
X, B, R, I, T, Q = 0x10000, 0x20000, 0x40000, 0x80000, 0x100000, 0x200000
SW0, SW1, SW2, SW3, SWM = 0x20000000, 0x40000000, 0x80000000, 0xC0000000, 0xE0000000
CACHED = 256
MAXRUNE = 0x10FFFF
NO_BREAK = {0x00A0, 0x2007, 0x202F}  # no-break spaces: print, not space/blank


# ----------------------------------------------------------------- UCD input

def _fields(path):
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.split("#", 1)[0].strip()
            if line:
                yield [x.strip() for x in line.split(";")]


def _span(s):
    if ".." in s:
        a, b = s.split("..")
        return int(a, 16), int(b, 16)
    return int(s, 16), int(s, 16)


def load_ucd(d):
    """General category, simple case maps, the needed binary properties and EAW."""
    gc = ["Cn"] * (MAXRUNE + 1)
    upper, lower = {}, {}
    first = None
    for f in _fields(os.path.join(d, "UnicodeData.txt")):
        cp, name, cat = int(f[0], 16), f[1], f[2]
        if name.endswith(", First>"):
            first = cp
            continue
        lo = first if name.endswith(", Last>") else cp
        first = None
        for c in range(lo, cp + 1):
            gc[c] = cat
        if f[12]:
            upper[cp] = int(f[12], 16)
        if f[13]:
            lower[cp] = int(f[13], 16)
    props = {}
    for fn in ("DerivedCoreProperties.txt", "PropList.txt"):
        for f in _fields(os.path.join(d, fn)):
            a, b = _span(f[0])
            props.setdefault(f[1], set()).update(range(a, b + 1))
    eaw = {}
    for f in _fields(os.path.join(d, "EastAsianWidth.txt")):
        a, b = _span(f[0])
        for c in range(a, b + 1):
            eaw[c] = f[1]
    return {"gc": gc, "upper": upper, "lower": lower, "props": props, "eaw": eaw}


# ------------------------------------------------------------- class policy

def hexval(c):
    if 0x30 <= c <= 0x39:
        return c - 0x30
    if 0x41 <= c <= 0x46 or 0x61 <= c <= 0x66:
        return (c | 0x20) - 0x61 + 10
    return 0


def ctype_c():
    """POSIX C locale: ASCII classes, nothing at 0x80..0xFF, identity beyond ASCII."""
    types, low, up = [0] * CACHED, list(range(CACHED)), list(range(CACHED))
    for c in range(128):
        t = 0
        if c < 0x20 or c == 0x7F:
            t |= C
        if c in (0x20, 0x09, 0x0A, 0x0B, 0x0C, 0x0D):
            t |= S
        if c in (0x20, 0x09):
            t |= B
        if 0x20 <= c < 0x7F:
            t |= R
        if 0x20 < c < 0x7F:
            t |= G
        if 0x41 <= c <= 0x5A:
            t |= U | A
            low[c] = c + 0x20
        if 0x61 <= c <= 0x7A:
            t |= L | A
            up[c] = c - 0x20
        if 0x30 <= c <= 0x39:
            t |= D
        if chr(c) in "0123456789ABCDEFabcdef":
            t |= X | hexval(c)
        if t & G and not t & (A | D):
            t |= P
        types[c] = t
    return types, low, up


def ctype_utf8(u, drop=()):
    """en_US.UTF-8 classes for every code point, from the UCD (policy in README)."""
    gc, props, eaw = u["gc"], u["props"], u["eaw"]
    alpha, upper_p, lower_p = props["Alphabetic"], props["Uppercase"], props["Lowercase"]
    space_p, ideo = props["White_Space"], props["Ideographic"]
    n = MAXRUNE + 1
    types = [0] * n
    for c in range(n):
        g = gc[c]
        if g in ("Cs", "Cn"):
            continue
        t = 0
        if g == "Cc" or g in ("Zl", "Zp"):
            t |= C
        if c in space_p and c not in NO_BREAK:
            t |= S
            if g == "Zs" or c == 0x09:
                t |= B
        graph = g not in ("Cc", "Zs", "Zl", "Zp")
        if graph:
            t |= G | R
        elif g == "Zs":
            t |= R
        if c in upper_p:
            t |= U
        if c in lower_p:
            t |= L
        if 0x30 <= c <= 0x39:
            t |= D
        elif c in alpha or (g == "Nd"):
            t |= A  # non-ASCII decimal digits count as alpha (alnum, not digit)
        if t & (U | L):
            t |= A
        if c < 0x80 and chr(c) in "0123456789ABCDEFabcdef":
            t |= X | hexval(c)
        if graph and not t & (A | D):
            t |= P
        if c in ideo:
            t |= I
        if t & R:
            t |= width_bits(c, g, eaw.get(c, "N"))
        types[c] = t
    low, up = list(range(n)), list(range(n))
    for c, m in u["lower"].items():
        if c not in drop:
            low[c] = m
    for c, m in u["upper"].items():
        if c not in drop:
            up[c] = m
    return types, low, up


def width_bits(c, g, w):
    if (g in ("Mn", "Me", "Cf") and c != 0x00AD) or 0x1160 <= c <= 0x11FF or c == 0x200B:
        return SW0
    if w in ("W", "F"):
        return SW2
    return SW1


# ---------------------------------------------------------- rune file output

def _type_ranges(types):
    """[(min, max, map, types|None)] over c >= 256; map != 0 means uniform type."""
    out, c, n = [], CACHED, len(types)
    while c < n:
        if types[c] == 0:
            c += 1
            continue
        s = c
        while c < n and types[c] != 0:
            c += 1
        run = types[s:c]
        # split into uniform sub-runs of >= 8, keep the rest as typed arrays
        i = 0
        while i < len(run):
            j = i
            while j < len(run) and run[j] == run[i]:
                j += 1
            if j - i >= 8:
                out.append((s + i, s + j - 1, run[i], None))
                i = j
            else:
                k = i
                while k < len(run):
                    m = k
                    while m < len(run) and run[m] == run[k]:
                        m += 1
                    if m - k >= 8:
                        break
                    k = m
                out.append((s + i, s + k - 1, 0, run[i:k]))
                i = k
    return out


def _map_ranges(m):
    out, c, n = [], CACHED, len(m)
    while c < n:
        if m[c] == c:
            c += 1
            continue
        s, d = c, m[c] - c
        while c + 1 < n and m[c + 1] != c + 1 and m[c + 1] - (c + 1) == d:
            c += 1
        out.append((s, c, m[s]))
        c += 1
    return out


def encode_rune(types, low, up, encoding, fmt="A", invalid=0xFFFD):
    """Serialize a rune locale. Tables shorter than 256 cover only the cache."""
    tr = _type_ranges(types) if len(types) > CACHED else []
    lr = _map_ranges(low) if len(low) > CACHED else []
    ur = _map_ranges(up) if len(up) > CACHED else []
    enc = encoding.encode("ascii")
    assert len(enc) < 32
    if fmt == "A":
        e, fake = ">", 0
        head = b"RuneMagA" + enc.ljust(32, b"\0") + struct.pack(">iii", fake, fake, invalid)
        tail = struct.pack(">10i", len(tr), fake, len(lr), fake, len(ur), fake, fake, 0, 0, fake)
        entry = lambda a, b, m: struct.pack(">iiIi", a, b, m & 0xFFFFFFFF, fake)
    elif fmt == "B":
        e = "<"
        head = b"RuneMagB" + enc.ljust(32, b"\0")
        tail = struct.pack("<5i", len(tr), len(lr), len(ur), 0, 0)
        entry = lambda a, b, m: struct.pack("<iiI", a, b, m & 0xFFFFFFFF)
    else:
        raise ValueError(fmt)
    out = [head,
           struct.pack(e + "256I", *types[:CACHED]),
           struct.pack(e + "256i", *low[:CACHED]),
           struct.pack(e + "256i", *up[:CACHED]),
           tail]
    out += [entry(a, b, m) for a, b, m, _ in tr]
    out += [entry(a, b, m) for a, b, m in lr]
    out += [entry(a, b, m) for a, b, m in ur]
    for a, b, m, arr in tr:
        if arr is not None:
            out.append(struct.pack(e + "%dI" % len(arr), *arr))
    return b"".join(out)


# ------------------------------------------------------- text categories

def lines(*vals):
    return ("\n".join(vals) + "\n").encode("utf-8")


MON = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
MONTH = ["January", "February", "March", "April", "May", "June", "July", "August",
         "September", "October", "November", "December"]
WDAY = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
WEEKDAY = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]


def text_categories(name):
    """LC_NUMERIC, LC_MONETARY, LC_TIME, LC_MESSAGES in the ldpart line format."""
    c = name == "C"
    time = lines(*MON, *MONTH, *WDAY, *WEEKDAY,
                 "%H:%M:%S",                                  # X_fmt
                 "%m/%d/%y" if c else "%m/%d/%Y",             # x_fmt
                 "%a %b %e %H:%M:%S %Y" if c else "%a %b %e %X %Y",  # c_fmt
                 "AM", "PM",
                 "%a %b %e %H:%M:%S %Z %Y",                   # date_fmt
                 *MONTH,                                      # alt_month
                 "md", "%I:%M:%S %p")                         # md_order, ampm_fmt
    if c:
        numeric = lines(".", "", "-1")
        monetary = lines("", "", "", "", "-1", "", "", *["-1"] * 14)
        messages = lines("^[yY]", "^[nN]", "yes", "no")
    else:
        numeric = lines(".", ",", "3;3")
        monetary = lines("USD ", "$", ".", ",", "3;3", "", "-", "2", "2",
                         "1", "0", "1", "0", "1", "1", "1", "1", "0", "0", "1", "1")
        messages = lines("^[yY]", "^[nN]", "yes", "no")
    return {"LC_NUMERIC": numeric, "LC_MONETARY": monetary, "LC_TIME": time,
            "LC_MESSAGES": messages}


# ----------------------------------------------------------------- driver

def generate(ucd_dir, out, fmt="A", drop=()):
    files = {}
    t, lo, up = ctype_c()
    files["C/LC_CTYPE"] = encode_rune(t, lo, up, "NONE", fmt)
    for k, v in text_categories("C").items():
        files["C/" + k] = v
    t, lo, up = ctype_utf8(load_ucd(ucd_dir), drop)
    files["en_US.UTF-8/LC_CTYPE"] = encode_rune(t, lo, up, "UTF-8", fmt)
    for k, v in text_categories("en_US.UTF-8").items():
        files["en_US.UTF-8/" + k] = v
    for rel, data in files.items():
        p = os.path.join(out, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "wb") as f:
            f.write(data)
    return sorted(files)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--ucd", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--format", choices=("A", "B"), default="A")
    ap.add_argument("--drop-case", action="append", default=[],
                    help="fault injection: omit this code point's case maps (e.g. U+00B5)")
    a = ap.parse_args(argv)
    drop = {int(x.upper().replace("U+", ""), 16) for x in a.drop_case}
    for rel in generate(a.ucd, a.out, a.format, drop):
        print(rel)
    return 0


if __name__ == "__main__":
    sys.exit(main())
