#!/usr/bin/env python3
"""Mutation tests for the host side (tools/twv.py). Each mutated scratch image or staging
input must be rejected; the unmodified ones must be accepted."""
import hashlib
import os
import struct
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "tools"))
import twv  # noqa: E402

NONCE = bytes(range(16))


def record(seq, kind, name, data, nonce=NONCE):
    d = hashlib.sha256(nonce + struct.pack("<II", seq, kind) + name + data).digest()
    h = b"TREC" + struct.pack("<IIIQ", seq, kind, len(name), len(data)) + nonce + d + bytes(24)
    return twv.pad(h + name + data)


def image(records, sectors=32, nonce=NONCE):
    img = bytearray(twv.scratch(sectors, nonce))
    body = b"".join(records)
    img[512:512 + len(body)] = body
    return bytes(img)


def good():
    return [record(0, 2, b"", b"hello"), record(1, 1, b"out.txt", b"data" * 300),
            record(2, 3, b"", struct.pack("<iI", 0, 2))]


class Extract(unittest.TestCase):
    def test_good(self):
        x = twv.extract(image(good()), NONCE)
        self.assertEqual((x["state"], x["status"], x["records"]), ("end", 0, 2))
        self.assertEqual(x["files"], {b"out.txt": b"data" * 300})

    def test_full_is_clean(self):
        r = good()[:2] + [record(2, 4, b"", struct.pack("<II", 5000, 2))]
        self.assertEqual(twv.extract(image(r), NONCE)["state"], "full")

    def reject(self, img, msg=None, nonce=NONCE):
        with self.assertRaises(twv.Bad) as c:
            twv.extract(img, nonce)
        if msg:
            self.assertIn(msg, str(c.exception))

    def test_mutations(self):
        g = image(good())
        cases = {
            "wrong run nonce": (g, "stale", bytes(16)),
            "no terminator": (image(good()[:2]), "terminator", NONCE),
            "empty scratch": (image([]), "terminator", NONCE),
            "stale record nonce": (image([good()[0], record(1, 1, b"x", b"y", nonce=bytes(16))]), "stale", NONCE),
            "sequence gap": (image([good()[0], record(2, 3, b"", struct.pack("<iI", 0, 1))]), "sequence", NONCE),
            "count mismatch": (image(good()[:2] + [record(2, 3, b"", struct.pack("<iI", 0, 9))]), "count", NONCE),
            "duplicate file": (image([record(0, 1, b"a", b"1"), record(1, 1, b"a", b"2"),
                                      record(2, 3, b"", struct.pack("<iI", 0, 2))]), "name", NONCE),
            "bad name": (image([record(0, 1, b"../x", b"1"), record(1, 3, b"", struct.pack("<iI", 0, 1))]), "name", NONCE),
            "dot-dot name": (image([record(0, 1, b"..", b"1"), record(1, 3, b"", struct.pack("<iI", 0, 1))]), "name", NONCE),
            "unknown kind": (image([record(0, 9, b"", b""), record(1, 3, b"", struct.pack("<iI", 0, 1))]), "kind", NONCE),
        }
        flip = bytearray(g)
        flip[512 + 96 + 600] ^= 1  # a byte of out.txt data
        cases["data bit flip"] = (bytes(flip), "digest", NONCE)
        pad = bytearray(g)
        pad[512 + 512 - 1] = 1  # padding after the log record
        cases["junk in padding"] = (bytes(pad), "padding", NONCE)
        tail = bytearray(g)
        tail[-1] = 1
        cases["junk after terminator"] = (bytes(tail), "after terminator", NONCE)
        hdr = bytearray(g)
        hdr[20] ^= 1
        cases["header digest"] = (bytes(hdr), "header digest", NONCE)
        trunc = g[:512 * 4]
        cases["truncated image"] = (trunc, "truncated", NONCE)
        base = twv.build("base", {b"a": b"1"})
        cases["not scratch"] = (base, "not scratch", NONCE)
        torn = image(good())[:512 * 3] + bytes(len(g) - 512 * 3)  # record 1 cut off mid-way
        cases["torn record"] = (torn, "digest", NONCE)
        for name, (img, msg, nonce) in cases.items():
            with self.subTest(name):
                self.reject(img, msg, nonce)
        self.assertGreaterEqual(len(cases), 16)


class Stage(unittest.TestCase):
    def test_reproducible_and_checked(self):
        files = {b"job": b"log x\n", b"b.txt": b"b" * 700}
        a, b = twv.build("input", files), twv.build("input", dict(reversed(list(files.items()))))
        self.assertEqual(a, b)
        self.assertEqual(twv.read_volume(a), files)
        bad = bytearray(a)
        bad[-1] ^= 1
        with self.assertRaises(twv.Bad):
            twv.read_volume(bytes(bad))

    def test_rejects_bad_names_and_links(self):
        for n in (b"A", b"", b"x/y", b"a" * 40, b"\xff", b".", b".."):
            with self.assertRaises(twv.Bad):
                twv.build("input", {n: b""})
        with tempfile.TemporaryDirectory() as d:
            os.symlink("/etc/hostname", os.path.join(d, "link"))
            with self.assertRaises(twv.Bad):
                twv.stage("input", d)


if __name__ == "__main__":
    unittest.main()
