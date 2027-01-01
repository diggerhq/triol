#!/usr/bin/env python3
"""Unit tests for the L05-5 generator and reader; no network, no UCD needed.

The full-range UCD and Darling-loader comparisons run in check.sh.
Original code (Apache-2.0).
"""
import os, struct, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import locale_gen as g
import locale_read as r
import mutate
import ucd_oracle as o


def c_file(fmt="A"):
    t, lo, up = g.ctype_c()
    return g.encode_rune(t, lo, up, "NONE", fmt)


def small_utf8(fmt="A"):
    """A tiny UTF-8 table with ranges: U+0100..0x17F alternating case pairs."""
    t, lo, up = g.ctype_c()
    n = 0x110000
    t = t + [0] * (n - 256)
    lo = lo + list(range(256, n))
    up = up + list(range(256, n))
    for c in range(0x100, 0x180):
        t[c] = 0x100 | 0x800 | 0x40000 | (1 << 30) | (0x8000 if c % 2 == 0 else 0x1000)
        if c % 2 == 0:
            lo[c] = c + 1
        else:
            up[c] = c - 1
    t[0x4E00] = 0x100 | 0x800 | 0x40000 | 0x80000 | (2 << 30)
    return g.encode_rune(t, lo, up, "UTF-8", fmt)


class CtypeTest(unittest.TestCase):
    def test_c_matches_posix(self):
        rl = r.RuneLocale(c_file())
        for c in range(0x300):
            cls, lo, up, w, val = o.expect_c(c)
            t = rl.rtype(c)
            self.assertEqual({k for k, b in o.BITS.items() if t & b}, cls, hex(c))
            self.assertEqual((rl.tolower(c), rl.toupper(c), rl.wcwidth(c)), (lo, up, w), hex(c))

    def test_formats_agree(self):
        a, b = r.RuneLocale(small_utf8("A")), r.RuneLocale(small_utf8("B"))
        self.assertEqual((a.fmt, b.fmt), ("A", "B"))
        for c in list(range(0x200)) + [0x4E00, 0x4E01, 0x10FFFF]:
            self.assertEqual((a.rtype(c), a.tolower(c), a.toupper(c), a.wcwidth(c)),
                             (b.rtype(c), b.tolower(c), b.toupper(c), b.wcwidth(c)), hex(c))

    def test_ext_lookups(self):
        rl = r.RuneLocale(small_utf8())
        self.assertEqual((rl.tolower(0x100), rl.toupper(0x101)), (0x101, 0x100))
        self.assertEqual((rl.wcwidth(0x100), rl.wcwidth(0x4E00), rl.wcwidth(0x4E01)), (1, 2, -1))
        self.assertEqual(rl.rtype(0x180), 0)

    def assertReject(self, data, code):
        with self.assertRaises(r.LocaleError) as cm:
            r.RuneLocale(data)
        self.assertEqual(cm.exception.code, code)

    def test_bad_magic(self):
        self.assertReject(mutate.mutate(small_utf8(), "magic"), "BAD_MAGIC")
        self.assertReject(b"RuneMagi" + small_utf8()[8:], "BAD_MAGIC")

    def test_overlap(self):
        self.assertReject(mutate.mutate(small_utf8(), "overlap"), "OVERLAPPING_RANGES")

    def test_truncated_and_trailing(self):
        d = small_utf8()
        self.assertReject(d[:100], "SHORT_FILE")
        self.assertReject(d[:-4], "TRUNCATED")
        self.assertReject(d + b"\0", "TRAILING_DATA")


class TextTest(unittest.TestCase):
    def test_round_trip(self):
        for name in ("C", "en_US.UTF-8"):
            for cat, data in g.text_categories(name).items():
                self.assertEqual(len(r.read_text(cat, data)),
                                 data.count(b"\n"), (name, cat))

    def test_rejects(self):
        num = g.text_categories("C")["LC_NUMERIC"]
        for data, code in ((b"", "EMPTY_FILE"), (num[:-1], "NO_FINAL_NEWLINE"),
                           (b".\n\n", "TOO_FEW_LINES"), (num + b"x\n", "TOO_MANY_LINES")):
            with self.assertRaises(r.LocaleError) as cm:
                r.read_text("LC_NUMERIC", data)
            self.assertEqual(cm.exception.code, code)


if __name__ == "__main__":
    unittest.main()
