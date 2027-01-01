#!/usr/bin/env python3
"""Offline tests for L05-5-1 (original, Apache-2.0). No network, no pinned data.

  TCOLL=path/to/tcoll [DARWIN=path/to/darwin-harness] test_collate.py

Builds a small table with collate_gen's own builder from a synthetic allkeys
(expansion, contraction, large table, implicit Han, undefined), checks the
order through tcoll, then damages the file one field at a time and requires
tcoll to reject it with the named error. With DARWIN set, the same damaged
files go through the Darwin-carried loader; its errno is printed next to ours.
"""
import os, struct, subprocess, sys, tempfile, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collate_gen as g  # noqa: E402

TCOLL = os.environ.get("TCOLL")
DARWIN = os.environ.get("DARWIN")
INFO = 24  # collate_info_t offset
CHARS = INFO + 144

ALLKEYS = {
    (0x20,): [(0x209, 0x20, 2)],
    (0x61,): [(0x2380, 0x20, 2)], (0x41,): [(0x2380, 0x20, 8)],
    (0x62,): [(0x23A0, 0x20, 2)], (0x63,): [(0x23C0, 0x20, 2)],
    (0x68,): [(0x2430, 0x20, 2)],
    (0x63, 0x68): [(0x23D0, 0x20, 2)],                                   # contraction
    (0x68, 0x61): [(0x2440, 0x20, 2)],
    (0xE6,): [(0x2380, 0x20, 4), (0, 0x11E, 4), (0x23E7, 0x20, 4)],      # expansion
    (0x301,): [(0, 0x24, 2)],
    (0x100,): [(0x2380, 0x32, 8)],                                       # large table
    (0x2F00,): [(0xFB40, 0x20, 4), (0xCE00, 0, 0)],                      # spelled-out implicit
}
ASSIGNED = {0x20, 0x41, 0x61, 0x62, 0x63, 0x68, 0xE6, 0x100, 0x301, 0x2F00, 0x4E00, 0x4E01}
UNIFIED = {0x4E00, 0x4E01}
BLOCKS = [(0x4E00, 0x9FFF, "CJK Unified Ideographs")]


def run(path, lines, codeset="utf8"):
    r = subprocess.run([TCOLL, path, codeset], input="".join(l + "\n" for l in lines),
                       capture_output=True, text=True)
    return r.returncode, r.stdout.split("\n")


def darwin(path):
    d = os.path.dirname(path)
    root, name = os.path.dirname(d), os.path.basename(d)
    r = subprocess.run([DARWIN, root, name], input="", capture_output=True, text=True)
    return r.stdout.strip().splitlines()[0] if r.stdout.strip() else f"rc={r.returncode}"


def h(s):
    return s.encode().hex() or "-"


class Collate(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp()
        cls.data = g.build_en_us(ALLKEYS, ASSIGNED, UNIFIED, BLOCKS)
        cls.path = cls.put("good", cls.data)

    @classmethod
    def put(cls, name, data):
        d = os.path.join(cls.tmp, name + ".UTF-8")
        os.makedirs(d, exist_ok=True)
        p = os.path.join(d, "LC_COLLATE")
        with open(p, "wb") as f:
            f.write(data)
        return p

    def test_c_file_layout(self):
        c = g.build_c()
        self.assertEqual(c[:12], b"DARWIN 1.0\n\0")
        self.assertEqual(len(c), 12 + 12 + 144 + 256 * 40)
        self.assertEqual(struct.unpack_from("<i", c, CHARS + 40 * 0x61)[0], 0x61)

    def test_ranks_start_at_two(self):
        ranks = g.rank_levels(g.en_us_entries(ALLKEYS, ASSIGNED, UNIFIED, BLOCKS))
        for r in ranks:
            self.assertEqual(min(r.values()), 2)

    def test_implicit_merge(self):
        ent = g.en_us_entries(ALLKEYS, ASSIGNED, UNIFIED, BLOCKS)
        self.assertEqual(ent[(0x2F00,)][0][0], ent[(0x4E00,)][0][0])
        self.assertLess(ent[(0x4E00,)][0][0], ent[(0x4E01,)][0][0])

    def test_implicit_pair_broken(self):
        bad = dict(ALLKEYS)
        bad[(0x2F01,)] = [(0xFB40, 0x20, 4)]
        with self.assertRaises(g.GenError):
            g.en_us_entries(bad, ASSIGNED, UNIFIED, BLOCKS)

    @unittest.skipUnless(TCOLL, "TCOLL not set")
    def test_order(self):
        order = ["", " ", "a", "A", "\u0100", "ab", "\u00e6", "b", "c", "ch", "h",
                 "\u4e00", "\u2f00", "\u4e01", "\u0378"]
        rc, out = run(self.path, [f"c {h(a)} {h(b)}" for a, b in zip(order, order[1:])])
        self.assertEqual(rc, 0)
        self.assertEqual(out[0], "LOADED")
        for (a, b), line in zip(zip(order, order[1:]), out[1:]):
            self.assertEqual(line, "c -1 -1", f"{a!r} < {b!r}")

    @unittest.skipUnless(TCOLL, "TCOLL not set")
    def test_xfrm_matches_coll(self):
        words = ["a", "A", "ab", "\u00e6", "ch", "c", "\u4e00", "\u0378", "a\u0301"]
        rc, out = run(self.path, [f"x {h(w)}" for w in words] +
                      [f"c {h(a)} {h(b)}" for a in words for b in words])
        keys = [bytes.fromhex(l.split()[1]) if l.split()[1] != "-" else b"" for l in out[1:1 + len(words)]]
        k = 1 + len(words)
        for i, a in enumerate(words):
            for j, b in enumerate(words):
                want = int(out[k].split()[1])
                self.assertEqual((keys[i] > keys[j]) - (keys[i] < keys[j]), want, f"{a!r} {b!r}")
                k += 1

    @unittest.skipUnless(TCOLL, "TCOLL not set")
    def test_rejections(self):
        d = self.data
        info = struct.unpack_from("<B10sB10iiii10i10i", d, INFO)
        nsub = info[16:19]
        sub0 = CHARS + 256 * 40
        chain0 = sub0 + 100 * sum(nsub)
        nchain = info[14]
        large0 = chain0 + 136 * nchain

        def at(off, fmt, *v):
            b = bytearray(d)
            struct.pack_into(fmt, b, off, *v)
            return bytes(b)

        cases = {
            "SHORT": d[:100],
            "LEGACY_FORMAT": b"1.1A\n" + d[5:],
            "BAD_MAGIC": b"DARWIX" + d[6:],
            "BAD_DIRECTIVE_COUNT": at(INFO, "<B", 0),
            "UNSUPPORTED_DIRECTIVE": at(INFO + 1, "<B", g.FORWARD | g.POSITION),
            "SUBST_DUP": at(INFO + 64 - 12, "<i", 1),
            "BAD_COUNT": at(INFO + 56, "<i", -1),
            "SIZE_MISMATCH": d[:-4],
            "BAD_SUBST": at(sub0, "<i", 0),
            "BAD_CHAIN": at(chain0, "<i", 0),
            "UNSORTED_LARGE": at(large0, "<i", 0x41),
            "UNSORTED_CHAIN": d[:chain0] + d[chain0 + 136:chain0 + 272] + d[chain0:chain0 + 136]
            + d[chain0 + 272:],
            "BAD_WEIGHT": at(CHARS + 40 * 0x61, "<i", info[3] + 1),
        }
        self.assertGreater(nchain, 1)
        for name, data in cases.items():
            p = self.put("bad-" + name.lower().replace("_", "-"), data)
            rc, out = run(p, [])
            theirs = f"  darwin: {darwin(p)}" if DARWIN else ""
            print(f"  reject {name}: tcoll {out[0]}{theirs}")
            self.assertEqual((rc, out[0]), (1, f"REJECT {name}"), name)


if __name__ == "__main__":
    unittest.main(verbosity=2)
