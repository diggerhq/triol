#!/usr/bin/env python3
"""L05-5 reader: parse and validate Darwin on-disk locale files.

  locale_read.py FILE...            validate; print a one-line summary per file
  locale_read.py --dump FILE OUT    write the 0..0x10FFFF answer table (see below)

LC_CTYPE: accepts RuneMagA (big-endian, pointer slots) and RuneMagB (native
little-endian). Rejects, by error code: SHORT_FILE, BAD_MAGIC, BAD_ENCODING,
TRUNCATED, BAD_RANGE (min > max or outside 0..0x10FFFF), UNSORTED_RANGES,
OVERLAPPING_RANGES, TRAILING_DATA. Lookups follow Darwin's semantics: the
256-entry cache below 256, a binary search of the ext ranges above.
Text categories (LC_NUMERIC, LC_MONETARY, LC_TIME, LC_MESSAGES): one value
per LF-terminated line, line counts as Darwin's ldpart loader requires.

The dump is 0x110000 records of four little-endian 32-bit words: runetype,
towlower, towupper, wcwidth (signed). Original code (Apache-2.0).
"""
import os, struct, sys

CACHED = 256
MAXRUNE = 0x10FFFF
SWM, SWS, R = 0xE0000000, 30, 0x40000


class LocaleError(Exception):
    def __init__(self, code, msg):
        super().__init__(f"{code}: {msg}")
        self.code = code


class RuneLocale:
    """A validated rune locale with Darwin lookup semantics."""

    def __init__(self, data):
        if len(data) < 8:
            raise LocaleError("SHORT_FILE", f"{len(data)} bytes")
        magic = data[:8]
        if magic == b"RuneMagA":
            self.fmt, e, head = "A", ">", 8 + 32 + 12
            counts_fmt, centry = ">10i", 16
        elif magic == b"RuneMagB":
            self.fmt, e, head = "B", "<", 8 + 32
            counts_fmt, centry = "<5i", 12
        else:
            raise LocaleError("BAD_MAGIC", f"magic {magic!r} is neither RuneMagA nor RuneMagB")
        tables = 3 * 4 * CACHED
        fixed = head + tables + struct.calcsize(counts_fmt)
        if len(data) < fixed:
            raise LocaleError("SHORT_FILE", f"{len(data)} bytes < header {fixed}")
        enc = data[8:40]
        if b"\0" not in enc:
            raise LocaleError("BAD_ENCODING", "encoding name is not NUL-terminated")
        self.encoding = enc.split(b"\0", 1)[0].decode("ascii", "replace")
        self.invalid = struct.unpack(">i", data[48:52])[0] if self.fmt == "A" else None
        self.runetype = list(struct.unpack_from(e + "256I", data, head))
        self.maplower = list(struct.unpack_from(e + "256i", data, head + 1024))
        self.mapupper = list(struct.unpack_from(e + "256i", data, head + 2048))
        cnt = struct.unpack_from(counts_fmt, data, head + tables)
        if self.fmt == "A":
            nt, nl, nu, varlen, ncc = cnt[0], cnt[2], cnt[4], cnt[7], cnt[8]
        else:
            nt, nl, nu, varlen, ncc = cnt
        for name, v in (("runetype", nt), ("maplower", nl), ("mapupper", nu),
                        ("variable_len", varlen), ("ncharclasses", ncc)):
            if v < 0:
                raise LocaleError("BAD_COUNT", f"{name} count {v}")
        off = fixed

        def take(n, what):
            nonlocal off
            if off + n > len(data):
                raise LocaleError("TRUNCATED", f"{what} needs {n} bytes at offset {off}, file is {len(data)}")
            b = data[off:off + n]
            off += n
            return b

        def entries(n, what):
            raw = take(n * centry, what + " ranges")
            out = []
            for i in range(n):
                a, b, m = struct.unpack_from(e + "iiI", raw, i * centry)
                out.append([a, b, m, None])
            self._check_ranges(out, what)
            return out

        self.types_ext = entries(nt, "runetype")
        self.lower_ext = entries(nl, "maplower")
        self.upper_ext = entries(nu, "mapupper")
        for r in self.lower_ext + self.upper_ext:
            r[2] = struct.unpack("i", struct.pack("I", r[2]))[0]  # maps are signed runes
        for r in self.types_ext:
            if r[2] == 0:
                n = r[1] - r[0] + 1
                r[3] = list(struct.unpack(e + "%dI" % n, take(4 * n, f"types of {r[0]:#x}..{r[1]:#x}")))
        self.charclasses = []
        raw = take(ncc * 18, "charclasses")
        for i in range(ncc):
            nm, mask = struct.unpack_from(e + "14sI", raw, i * 18)
            self.charclasses.append((nm.split(b"\0", 1)[0].decode("ascii", "replace"), mask))
        self.variable = take(varlen, "variable")
        if off != len(data):
            raise LocaleError("TRAILING_DATA", f"{len(data) - off} bytes after offset {off}")

    @staticmethod
    def _check_ranges(rs, what):
        prev = None
        for a, b, _m, _t in rs:
            if a > b or a < 0 or b > MAXRUNE:
                raise LocaleError("BAD_RANGE", f"{what} range {a:#x}..{b:#x}")
            if prev is not None:
                if a <= prev[1] and b >= prev[0]:
                    raise LocaleError("OVERLAPPING_RANGES",
                                      f"{what} range {a:#x}..{b:#x} overlaps {prev[0]:#x}..{prev[1]:#x}")
                if a < prev[0]:
                    raise LocaleError("UNSORTED_RANGES", f"{what} range {a:#x} after {prev[0]:#x}")
            prev = (a, b)

    @staticmethod
    def _find(rs, c):
        lo, hi = 0, len(rs)
        while lo < hi:
            mid = (lo + hi) // 2
            r = rs[mid]
            if r[0] <= c <= r[1]:
                return r
            if c > r[1]:
                lo = mid + 1
            else:
                hi = mid
        return None

    def rtype(self, c):
        if 0 <= c < CACHED:
            return self.runetype[c]
        r = self._find(self.types_ext, c)
        if r is None:
            return 0
        return r[3][c - r[0]] if r[3] is not None else r[2]

    def _map(self, cache, ext, c):
        if 0 <= c < CACHED:
            return cache[c]
        r = self._find(ext, c)
        return c if r is None else r[2] + c - r[0]

    def tolower(self, c):
        return self._map(self.maplower, self.lower_ext, c)

    def toupper(self, c):
        return self._map(self.mapupper, self.upper_ext, c)

    def wcwidth(self, c):
        if c == 0:
            return 0
        x = self.rtype(c) & (SWM | R)
        if x & SWM:
            return (x & SWM) >> SWS
        return 1 if x & R else -1

    def dump(self):
        out = bytearray()
        for c in range(MAXRUNE + 1):
            out += struct.pack("<Iiii", self.rtype(c), self.tolower(c),
                               self.toupper(c), self.wcwidth(c))
        return bytes(out)


# Field names per category, in file order; (min lines, max lines) as ldpart checks.
FIELDS = {
    "LC_NUMERIC": (["decimal_point", "thousands_sep", "grouping"], 3),
    "LC_MONETARY": (["int_curr_symbol", "currency_symbol", "mon_decimal_point",
                     "mon_thousands_sep", "mon_grouping", "positive_sign", "negative_sign",
                     "int_frac_digits", "frac_digits", "p_cs_precedes", "p_sep_by_space",
                     "n_cs_precedes", "n_sep_by_space", "p_sign_posn", "n_sign_posn",
                     "int_p_cs_precedes", "int_n_cs_precedes", "int_p_sep_by_space",
                     "int_n_sep_by_space", "int_p_sign_posn", "int_n_sign_posn"], 15),
    "LC_TIME": ([f"mon[{i}]" for i in range(12)] + [f"month[{i}]" for i in range(12)] +
                [f"wday[{i}]" for i in range(7)] + [f"weekday[{i}]" for i in range(7)] +
                ["X_fmt", "x_fmt", "c_fmt", "am", "pm", "date_fmt"] +
                [f"alt_month[{i}]" for i in range(12)] + ["md_order", "ampm_fmt"], 58),
    "LC_MESSAGES": (["yesexpr", "noexpr", "yesstr", "nostr"], 2),
}


def read_text(category, data):
    names, minimum = FIELDS[category]
    if not data:
        raise LocaleError("EMPTY_FILE", category)
    if not data.endswith(b"\n"):
        raise LocaleError("NO_FINAL_NEWLINE", category)
    vals = data[:-1].split(b"\n")
    if len(vals) < minimum:
        raise LocaleError("TOO_FEW_LINES", f"{category} has {len(vals)} lines, needs {minimum}")
    if len(vals) > len(names):
        raise LocaleError("TOO_MANY_LINES", f"{category} has {len(vals)} lines, at most {len(names)}")
    return {n: v.decode("utf-8") for n, v in zip(names, vals)}


def read_file(path):
    base = os.path.basename(path)
    with open(path, "rb") as f:
        data = f.read()
    if base == "LC_CTYPE":
        return RuneLocale(data)
    if base in FIELDS:
        return read_text(base, data)
    raise LocaleError("UNKNOWN_CATEGORY", base)


def main(argv):
    if argv[:1] == ["--dump"] and len(argv) == 3:
        with open(argv[1], "rb") as f:
            rl = RuneLocale(f.read())
        with open(argv[2], "wb") as f:
            f.write(rl.dump())
        return 0
    if not argv:
        print(__doc__)
        return 2
    rc = 0
    for p in argv:
        try:
            v = read_file(p)
            if isinstance(v, RuneLocale):
                print(f"OK {p} {v.fmt} encoding={v.encoding} ranges={len(v.types_ext)}/"
                      f"{len(v.lower_ext)}/{len(v.upper_ext)}")
            else:
                print(f"OK {p} {len(v)} fields")
        except LocaleError as e:
            print(f"REJECT {p} {e}")
            rc = 1
    return rc


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
