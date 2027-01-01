#!/usr/bin/env python3
"""Offline tests for readback.py: comparison, tolerance, naming, formats, spec checks and the
checkpoint protocol against a fake QEMU (tests/fake_qemu.py). No QEMU needed."""
import json
import os
import struct
import sys
import tempfile
import unittest
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import readback as rb  # noqa: E402

SPEC = os.path.join(HERE, "vectors", "rects.json")


def paint(frame, r, rgb):
    x, y, w, h = r
    b = bytearray(frame.rgb)
    for yy in range(y, y + h):
        b[(yy * frame.w + x) * 3:(yy * frame.w + x + w) * 3] = bytes(rgb) * w
    return rb.Frame(frame.w, frame.h, b)


def ppm(frame):
    return b"P6\n%d %d\n255\n" % (frame.w, frame.h) + frame.rgb


class Compare(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.specs = rb.load_spec(SPEC)
        cls.desktop, cls.focus, cls.closed = cls.specs

    def test_exact_frames_pass(self):
        for i, s in enumerate(self.specs):
            r = rb.compare(s.frame, s, self.specs[:i])
            self.assertEqual((r["verdict"], r["mismatched"], r["first"]), ("pass", 0, None))

    def test_stale_rectangle_is_named(self):
        # focus frame with window-a still showing the desktop colour
        got = paint(self.focus.frame, (16, 32, 128, 96), (0x3a, 0x7b, 0xd5))
        r = rb.compare(got, self.focus, [self.desktop])
        self.assertEqual(r["verdict"], "fail")
        f = r["first"]
        self.assertEqual(f["rect"], {"x": 16, "y": 32, "w": 128, "h": 96})
        self.assertEqual(f["element"], "window-a")
        self.assertEqual((f["expected"], f["got"]), ("#7a8794", "#3a7bd5"))
        self.assertEqual(f["stale_from"], {"checkpoint": "desktop", "element": "window-a"})
        self.assertIn("'window-a'", r["why"])
        self.assertEqual(r["by_element"], {"window-a": 128 * 96})

    def test_stale_old_cursor_names_background(self):
        # cursor moved but its old position was never repainted
        got = paint(self.focus.frame, (100, 180, 8, 12), (255, 255, 255))
        r = rb.compare(got, self.focus, [self.desktop])
        f = r["first"]
        self.assertEqual(f["rect"], {"x": 100, "y": 180, "w": 8, "h": 12})
        self.assertEqual(f["element"], "background")
        self.assertEqual(f["stale_from"], {"checkpoint": "desktop", "element": "cursor"})

    def test_wrong_not_stale(self):
        got = paint(self.focus.frame, (20, 40, 10, 10), (1, 2, 3))
        f = rb.compare(got, self.focus, [self.desktop])["first"]
        self.assertEqual(f["rect"], {"x": 20, "y": 40, "w": 10, "h": 10})
        self.assertIsNone(f["stale_from"])

    def test_first_rectangle_is_raster_first_and_connected(self):
        got = paint(self.desktop.frame, (200, 180, 5, 5), (9, 9, 9))
        got = paint(got, (50, 20, 4, 2), (9, 9, 9))
        got = paint(got, (52, 22, 2, 6), (9, 9, 9))  # L shape below it
        r = rb.compare(got, self.desktop)
        self.assertEqual(r["first"]["rect"], {"x": 50, "y": 20, "w": 4, "h": 8})
        self.assertEqual(r["first"]["pixels"], 8 + 12)
        self.assertEqual(r["mismatched"], 20 + 25)

    def test_diagonal_pixels_join(self):
        got = paint(self.desktop.frame, (60, 60, 1, 1), (9, 9, 9))
        got = paint(got, (61, 61, 1, 1), (9, 9, 9))
        self.assertEqual(rb.compare(got, self.desktop)["first"]["rect"], {"x": 60, "y": 60, "w": 2, "h": 2})

    def test_channel_tolerance(self):
        exp = rb.Expected("t", 4, 4, b"\x10\x20\x30", [], [], {"channel": 2, "pixels": 0})
        self.assertEqual(rb.compare(paint(exp.frame, (1, 1, 1, 1), (0x12, 0x1e, 0x30)), exp)["verdict"], "pass")
        r = rb.compare(paint(exp.frame, (1, 1, 1, 1), (0x13, 0x20, 0x30)), exp)
        self.assertEqual((r["verdict"], r["first"]["first_pixel"]), ("fail", [1, 1]))

    def test_pixel_budget(self):
        exp = rb.Expected("t", 4, 4, b"\x00\x00\x00", [], [], {"channel": 0, "pixels": 2})
        self.assertEqual(rb.compare(paint(exp.frame, (0, 0, 2, 1), (1, 1, 1)), exp)["verdict"], "pass")
        r = rb.compare(paint(exp.frame, (0, 0, 3, 1), (1, 1, 1)), exp)
        self.assertEqual((r["verdict"], r["mismatched"]), ("fail", 3))

    def test_ignore(self):
        exp = rb.Expected("t", 8, 8, b"\x00\x00\x00", [], [(2, 2, 2, 2)], {"channel": 0, "pixels": 0})
        self.assertEqual(rb.compare(paint(exp.frame, (2, 2, 2, 2), (5, 5, 5)), exp)["verdict"], "pass")
        self.assertEqual(rb.compare(paint(exp.frame, (2, 2, 3, 2), (5, 5, 5)), exp)["mismatched"], 2)

    def test_size_mismatch(self):
        r = rb.compare(rb.Frame(320, 200, bytes(320 * 200 * 3)), self.desktop)
        self.assertEqual(r["verdict"], "fail")
        self.assertIn("320x200", r["why"])

    def test_blank_frame(self):
        r = rb.compare(rb.Frame(320, 240, bytes(320 * 240 * 3)), self.desktop)
        self.assertEqual(r["mismatched"], 320 * 240)
        self.assertEqual(r["first"]["rect"], {"x": 0, "y": 0, "w": 320, "h": 240})
        self.assertEqual(r["first"]["element"], "panel")

    def test_reference_image(self):
        exp = rb.Expected("ref", 320, 240, self.closed.frame, [], [], {"channel": 0, "pixels": 0})
        self.assertEqual(rb.compare(self.closed.frame, exp)["verdict"], "pass")
        r = rb.compare(self.focus.frame, exp)
        self.assertEqual(r["first"]["rect"], {"x": 168, "y": 48, "w": 136, "h": 120})


class Formats(unittest.TestCase):
    def frame(self):
        return rb.Frame(5, 3, bytes(range(45)))

    def test_ppm(self):
        f = rb.read_ppm(ppm(self.frame()))
        self.assertEqual(f.rgb, self.frame().rgb)
        for bad in (b"P5\n5 3\n255\n" + bytes(45), b"P6\n5 3\n65535\n" + bytes(90), b"P6\n5 3\n255\n" + bytes(44)):
            with self.assertRaises(rb.Bad):
                rb.read_ppm(bad)

    def test_png_roundtrip(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "a.png")
            rb.write_png(self.frame(), p)
            self.assertEqual(rb.load_image(p).rgb, self.frame().rgb)

    def test_png_filters_and_alpha(self):
        # Hand-encode RGBA rows with filters 1..4 and check the decoder undoes them.
        w, h = 3, 4
        px = [[(x * 40 + y, y * 50 + x, (x ^ y) * 30, 255) for x in range(w)] for y in range(h)]
        raw, prev = b"", [0] * (w * 4)
        for y, f in enumerate((1, 2, 3, 4)):
            line = [c for p in px[y] for c in p]
            enc = []
            for i, v in enumerate(line):
                a = line[i - 4] if i >= 4 else 0
                b = prev[i]
                c = prev[i - 4] if i >= 4 else 0
                if f == 1:
                    pr = a
                elif f == 2:
                    pr = b
                elif f == 3:
                    pr = (a + b) >> 1
                else:
                    e = a + b - c
                    pa, pb, pc = abs(e - a), abs(e - b), abs(e - c)
                    pr = a if pa <= pb and pa <= pc else (b if pb <= pc else c)
                enc.append((v - pr) & 0xFF)
            raw += bytes([f] + enc)
            prev = line

        def chunk(k, b):
            return struct.pack(">I", len(b)) + k + b + struct.pack(">I", zlib.crc32(k + b))
        data = (rb.PNG_SIG + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
                + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
        f = rb.read_png(data)
        self.assertEqual(f.rgb, bytes(c for row in px for p in row for c in p[:3]))


class Spec(unittest.TestCase):
    def load(self, s):
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            json.dump(s, f)
        try:
            return rb.load_spec(f.name)
        finally:
            os.unlink(f.name)

    def base(self, **kw):
        c = {"name": "a", "background": "#000000", "rects": [{"name": "r", "x": 0, "y": 0, "w": 2, "h": 2, "color": "#ffffff"}]}
        c.update(kw)
        return {"v": 0, "width": 4, "height": 4, "checkpoints": [c]}

    def test_ok(self):
        self.assertEqual(self.load(self.base())[0].frame.px(1, 1), (255, 255, 255))

    def test_rejects(self):
        bad = [
            dict(self.base(), v=1),
            self.base(rects=[{"name": "r", "x": 3, "y": 0, "w": 2, "h": 1, "color": "#ffffff"}]),
            self.base(rects=[{"name": "r", "x": 0, "y": 0, "w": 0, "h": 1, "color": "#ffffff"}]),
            self.base(rects=[{"name": "r", "x": -1, "y": 0, "w": 1, "h": 1, "color": "#ffffff"}]),
            self.base(rects=[{"name": "r", "x": 0, "y": 0, "w": 1, "h": 1, "color": "white"}]),
            self.base(rects=[{"name": "background", "x": 0, "y": 0, "w": 1, "h": 1, "color": "#ffffff"}]),
            self.base(rects=[{"name": "r", "x": 0.5, "y": 0, "w": 1, "h": 1, "color": "#ffffff"}]),
            self.base(name="Bad Name"),
            self.base(background="#fff"),
            self.base(tolerance={"channel": 256}),
            dict(self.base(), checkpoints=[]),
            dict(self.base(), checkpoints=self.base()["checkpoints"] * 2),
        ]
        for s in bad:
            with self.assertRaises(rb.Bad, msg=json.dumps(s)):
                self.load(s)


class Protocol(unittest.TestCase):
    """run() against tests/fake_qemu.py: the grader must not trust guest lines."""

    @classmethod
    def setUpClass(cls):
        cls.specs = rb.load_spec(SPEC)
        cls.tmp = tempfile.TemporaryDirectory()
        cls.frames = {}
        for s in cls.specs:
            p = os.path.join(cls.tmp.name, f"{s.name}.ppm")
            with open(p, "wb") as f:
                f.write(ppm(s.frame))
            cls.frames[s.name] = p
        stale = paint(cls.specs[1].frame, (16, 32, 128, 96), (0x3a, 0x7b, 0xd5))
        cls.frames["stale"] = os.path.join(cls.tmp.name, "stale.ppm")
        with open(cls.frames["stale"], "wb") as f:
            f.write(ppm(stale))

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def go(self, steps):
        d = tempfile.mkdtemp(dir=self.tmp.name)
        sp = os.path.join(d, "script.json")
        with open(sp, "w") as f:
            json.dump(steps, f)
        old = (rb.QEMU, os.environ.get("FAKE_QEMU_SCRIPT"))
        rb.QEMU = os.path.join(HERE, "tests", "fake_qemu.py")
        os.environ["FAKE_QEMU_SCRIPT"] = sp
        try:
            return rb.run("guest.elf", self.specs, os.path.join(d, "out"), timeout=10)
        finally:
            rb.QEMU = old[0]

    def cp(self, name, show=None):
        return [{"show": self.frames[show or name]}, {"say": f"RB CHECKPOINT {name}"}, {"ack": True}]

    def good(self):
        return [{"say": "RB BOOT"}] + self.cp("desktop") + self.cp("focus") + self.cp("closed")

    def test_pass(self):
        r = self.go(self.good() + [{"say": "RB DONE"}])
        self.assertEqual(r["verdict"], "pass", r)
        self.assertEqual([c["checkpoint"] for c in r["checkpoints"]], ["desktop", "focus", "closed"])

    def test_stale_frame_fails_and_names_rect(self):
        s = [{"say": "RB BOOT"}] + self.cp("desktop") + self.cp("focus", "stale") + self.cp("closed") + [{"say": "RB DONE"}]
        r = self.go(s)
        self.assertEqual(r["verdict"], "fail")
        c = r["checkpoints"][1]
        self.assertEqual((c["checkpoint"], c["first"]["element"]), ("focus", "window-a"))
        self.assertEqual(c["first"]["stale_from"]["checkpoint"], "desktop")
        self.assertEqual(r["checkpoints"][2]["verdict"], "pass")

    def test_guest_claims_do_not_count(self):
        # Correct checkpoint lines, wrong pixels on screen.
        s = [{"say": "RB BOOT"}] + self.cp("desktop") + self.cp("focus", "desktop") + self.cp("closed") + [{"say": "RB DONE"}]
        self.assertEqual(self.go(s)["verdict"], "fail")

    def test_protocol_failures(self):
        cases = {
            "missing DONE": self.good() + [{"exit": 0}],
            "early DONE": [{"say": "RB BOOT"}] + self.cp("desktop") + [{"say": "RB DONE"}],
            "out of order": [{"say": "RB BOOT"}] + self.cp("focus") + [{"say": "RB DONE"}],
            "extra": self.good() + self.cp("closed") + [{"say": "RB DONE"}],
            "guest fail": [{"say": "RB BOOT"}] + self.cp("desktop") + [{"say": "RB FAIL transfer Timeout"}],
            "panic": [{"say": "RB PANIC boom"}],
        }
        for what, steps in cases.items():
            r = self.go(steps)
            self.assertEqual((r["verdict"], r["protocol"]), ("fail", "fail"), what)

    def test_timeout(self):
        steps = [{"say": "RB BOOT"}] + self.cp("desktop")[:2]  # never acks, never finishes
        d = tempfile.mkdtemp(dir=self.tmp.name)
        sp = os.path.join(d, "s.json")
        with open(sp, "w") as f:
            json.dump(steps + [{"ack": True}, {"ack": True}], f)
        old = rb.QEMU
        rb.QEMU = os.path.join(HERE, "tests", "fake_qemu.py")
        os.environ["FAKE_QEMU_SCRIPT"] = sp
        try:
            r = rb.run("guest.elf", self.specs, os.path.join(d, "out"), timeout=2)
        finally:
            rb.QEMU = old
        self.assertEqual(r["protocol"], "fail")
        self.assertIn("timeout", r["why"])


if __name__ == "__main__":
    unittest.main()
