#!/usr/bin/env python3
"""Unit tests for tools/dat.py on synthetic archives (no network, no ICU). Original."""
import os
import struct
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "tools"))
import dat  # noqa: E402


def item(fmt, ver, body=b"x" * 8):
    info = struct.pack("<HHBBBB", 20, 0, 0, 0, 2, 0) + fmt + bytes([1, 0, 0, 0]) + bytes(ver)
    hdr = struct.pack("<HBB", 32, 0xDA, 0x27) + info
    return hdr + b"\0" * (32 - len(hdr)) + body


def archive(pkg="icudt78l", uni=(17, 0, 0, 0), extra=()):
    items = [(f"{pkg}/{n}", item(f, uni)) for n, f in dat.UNICODE_ITEMS.items()]
    items += [(f"{pkg}/{n}", item(b"ResB", (1, 0, 0, 0))) for n in extra]
    return dat.build(item(b"CmnD", (1, 0, 0, 0), b"")[:32], items)


def run(*args):
    with tempfile.NamedTemporaryFile(delete=False) as f:
        f.write(args[0])
    try:
        return dat.main([args[1], f.name, *args[2:]])
    finally:
        os.remove(f.name)


class Dat(unittest.TestCase):
    def test_roundtrip(self):
        a = archive(extra=["root.res"])
        hdr, items = dat.parse(a)
        self.assertEqual(dat.build(hdr, items), a)
        self.assertEqual(len(items), len(dat.UNICODE_ITEMS) + 1)

    def test_version_pass(self):
        self.assertEqual(run(archive(), "version", "--expect-unicode", "17.0",
                             "--expect-package", "icudt78l"), 0)

    def test_other_unicode_version_rejected(self):
        # negative control: same package name, Unicode 18 property data
        self.assertEqual(run(archive(uni=(18, 0, 0, 0)), "version", "--expect-unicode", "17.0"), 1)

    def test_mixed_versions_rejected(self):
        a = archive()
        hdr, items = dat.parse(a)
        items[0] = (items[0][0], item(b"unam", (16, 0, 0, 0)))
        self.assertEqual(run(dat.build(hdr, items), "version"), 1)

    def test_other_package_rejected(self):
        self.assertEqual(run(archive(pkg="icudt79l"), "version", "--expect-package", "icudt78l"), 1)

    def test_denied_item(self):
        a = archive(extra=["brkitr/cjdict.dict"])
        self.assertEqual(run(a, "version", "--deny", "brkitr/cjdict.dict"), 1)
        with tempfile.TemporaryDirectory() as d:
            src, out = os.path.join(d, "a.dat"), os.path.join(d, "b.dat")
            with open(src, "wb") as f:
                f.write(a)
            self.assertEqual(dat.main(["remove", src, out, "brkitr/cjdict.dict"]), 0)
            self.assertEqual(dat.main(["version", out, "--deny", "brkitr/cjdict.dict"]), 0)
            self.assertEqual(dat.main(["remove", src, out, "brkitr/absent.dict"]), 1)

    def test_not_an_archive(self):
        self.assertEqual(run(b"\0" * 64, "version"), 1)
        self.assertEqual(run(item(b"unam", (17, 0, 0, 0)), "version"), 1)


if __name__ == "__main__":
    unittest.main()
