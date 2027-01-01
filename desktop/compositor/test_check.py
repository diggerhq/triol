#!/usr/bin/env python3
"""Self-tests for check.py: the expected-frame model and the grader must reject
each mutation of a correct readback."""

import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check  # noqa: E402

SCENE = json.load(open(check.SCENE))
W, H = SCENE["output"]["width"], SCENE["output"]["height"]
GOOD_LOG = ["compositor: CLIENT 1 MAP surface 3 at 64,48", "compositor: CLIENT 1 MAP surface 7 at 160,128"]


def ppm(path, fb):
    with open(path, "wb") as f:
        f.write(f"P6\n{W} {H}\n255\n".encode())
        f.write(bytes(c for p in fb for c in ((p >> 16) & 255, (p >> 8) & 255, p & 255)))


class ModelTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.fb = check.expected_frame(SCENE)

    def px(self, x, y):
        return self.fb[y * W + x]

    def test_hand_probes(self):
        self.assertEqual(self.px(0, 0), 0x1D2B36)                 # background
        self.assertEqual(self.px(64, 48), 0x3060A0)               # A origin: even checker cell
        self.assertEqual(self.px(64 + 20, 48), 0xE0E0E0)          # next cell (20 buffer px = 20 output px at scale 2)
        self.assertEqual(self.px(64 + 40, 48 + 40), 0xD0A000)     # buffer-damage update
        self.assertEqual(self.px(64 + 340, 48 + 250), 0x00A070)   # surface-damage update, right of B
        # B at (160,128), scale 1 upscaled x2; its square at buffer (10,10) is output (180,148).
        self.assertEqual(self.px(180, 148), 0xF0F0F0)
        # B's last pixel (399,287) lies over A's surface-damage fill 0x00a070 (buffer 335,239).
        dst = 0x00A070
        exp = ((0x80 + ((dst >> 16) * 127 + 127) // 255) << 16) | ((((dst >> 8) & 255) * 127 + 127) // 255 << 8) \
            | (0x40 + ((dst & 255) * 127 + 127) // 255)
        self.assertEqual(self.px(399, 287), exp)
        self.assertEqual(self.px(400, 287), dst)                  # just right of B
        self.assertEqual(self.px(464, 348), 0x1D2B36)             # just past A

    def test_blend(self):
        self.assertEqual(check.blend(0xFF123456, 0), 0x123456)
        self.assertEqual(check.blend(0x00000000, 0x654321), 0x654321)
        self.assertEqual(check.blend(0x80800000, 0xFFFFFF), 0xFF7F7F)


class GradeTest(unittest.TestCase):
    def grade(self, fb, log=GOOD_LOG):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "r.ppm")
            ppm(p, fb)
            return check.grade(SCENE, "t", p, log)

    def test_good_passes(self):
        good = check.expected_frame(SCENE)
        self.assertEqual(self.grade(good)["readback"], "pass")
        stale = check.expected_frame(SCENE, skip_buffer_damage=True)
        neg = self.grade(stale)
        self.assertEqual(check.verdict(SCENE, self.grade(good), neg), [])

    def test_mutations_fail(self):
        good = check.expected_frame(SCENE)
        muts = {
            "one pixel": lambda f: f.__setitem__(W * 300 + 300, f[W * 300 + 300] ^ 1),
            "row shift": lambda f: f.__setitem__(slice(W * 67, W * 68), f[W * 68:W * 69]),  # checker cell edge
            "blank": lambda f: f.__setitem__(slice(0, W * H), [0] * (W * H)),
            "stale rect": lambda f: f.__setitem__(slice(0, W * H), check.expected_frame(SCENE, skip_buffer_damage=True)),
        }
        for name, m in muts.items():
            f = list(good)
            m(f)
            self.assertEqual(self.grade(f)["readback"], "fail", name)

    def test_verdict_rejects_bad_controls(self):
        good = self.grade(check.expected_frame(SCENE))
        # A negative that passes, or fails elsewhere than the stale rectangle, is a bad control.
        self.assertTrue(check.verdict(SCENE, good, good))
        f = check.expected_frame(SCENE)
        f[0] = 0
        self.assertTrue(check.verdict(SCENE, good, self.grade(f)))
        # A negative that fails through the log, not the readback, is a bad control too.
        stale = self.grade(check.expected_frame(SCENE, skip_buffer_damage=True), GOOD_LOG + ["x: T0 UNSUPPORTED a.b"])
        self.assertTrue(check.verdict(SCENE, good, stale))
        # A clean run with an unsupported request fails.
        bad = self.grade(check.expected_frame(SCENE), GOOD_LOG + ["x: T0 UNSUPPORTED a.b"])
        self.assertTrue(check.verdict(SCENE, bad, self.grade(check.expected_frame(SCENE, skip_buffer_damage=True))))

    def test_threads_ledger(self):
        ok = "guest: TIROL THREADS F03 end ProcessExit spawned 2 switches 12 client_exit Some(0) reaped 1 released 2 held 0"
        self.assertEqual(check.threads_errors("g", [ok]), [])
        self.assertTrue(check.threads_errors("g", []))
        self.assertTrue(check.threads_errors("g", [ok.replace("released 2 held 0", "released 1 held 1")]))
        self.assertTrue(check.threads_errors("g", [ok.replace("ProcessExit", "Deadlock")]))
        self.assertTrue(check.threads_errors("g", [ok.replace("Some(0)", "Some(1)")]))
        self.assertTrue(check.threads_errors("g", [ok.replace("switches 12", "switches 1")]))


if __name__ == "__main__":
    unittest.main()
