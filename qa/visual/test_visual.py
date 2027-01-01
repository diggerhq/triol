"""Host unit tests for qa/visual (E03). Run: python3 -m unittest -v qa.visual.test_visual"""
import json
import math
import os
import struct
import tempfile
import unittest
import zlib

from qa.visual import axdiff, compare, demo, inputscript, png, raster
from qa.visual.fake_app import FakeDemo


def _load(path):
    with open(path) as f:
        return json.load(f)


HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = _load(os.path.join(HERE, "vectors", "demo-script.json"))


class PNGTest(unittest.TestCase):
    def test_roundtrip(self):
        img = raster.render(demo.build({})["scene"], "grid4")
        back = png.decode(png.encode(img))
        self.assertEqual((back.w, back.h, back.px), (img.w, img.h, img.px))

    def test_all_filters_and_rgb(self):
        # 3x2 RGB image, rows written with filters 1..4 must decode to the same pixels
        rows = [bytes([10, 20, 30, 40, 50, 60, 70, 80, 90]), bytes([15, 25, 35, 45, 55, 65, 75, 85, 95])]
        for ft in (1, 2, 3, 4):
            raw, prev = bytearray(), bytes(9)
            for r in rows:
                f = bytearray(9)
                for i in range(9):
                    a = r[i - 3] if i >= 3 else 0
                    b, c = prev[i], prev[i - 3] if i >= 3 else 0
                    pred = {1: a, 2: b, 3: (a + b) // 2, 4: png._paeth(a, b, c)}[ft]
                    f[i] = (r[i] - pred) & 255
                raw += bytes([ft]) + f
                prev = r

            def ch(t, b):
                return struct.pack(">I", len(b)) + t + b + struct.pack(">I", zlib.crc32(t + b))
            data = png.SIG + ch(b"IHDR", struct.pack(">IIBBBBB", 3, 2, 8, 2, 0, 0, 0)) + ch(b"IDAT", zlib.compress(bytes(raw))) + ch(b"IEND", b"")
            img = png.decode(data)
            self.assertEqual(img.get(2, 1), (75, 85, 95, 255), ft)
            self.assertEqual(img.get(0, 0), (10, 20, 30, 255), ft)

    def test_bad_crc_rejected(self):
        data = bytearray(png.encode(png.Image(2, 2)))
        data[20] ^= 1
        with self.assertRaises(png.PNGError):
            png.decode(bytes(data))


class CompareTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.ref = demo.build({})
        cls.exp = raster.render(cls.ref["scene"], "grid4")

    def test_aa_only_difference_passes(self):
        for aa in ("rooks8", "grid8"):
            v = compare.compare(self.exp, raster.render(self.ref["scene"], aa), self.ref["regions"])
            self.assertEqual(v["status"], "pass", compare.summary(v))
            self.assertTrue(any(s["aa"] for s in v["regions"]), "AA mask never used: the pair is not AA-different")

    def test_shapes_scene_aa_only(self):
        # lines at many angles, circles, a polygon and a gradient
        ops = [{"op": "hgrad", "x": 0, "y": 0, "w": 96, "h": 96, "from": [250, 250, 250], "to": [200, 210, 230]}]
        # rays start 6 px out: a hub where 12 sub-pixel lines meet is beyond the
        # documented tolerance (README, "Limits")
        for k in range(12):
            c, s_ = math.cos(k * math.pi / 12), math.sin(k * math.pi / 12)
            ops.append({"op": "line", "pts": [[48 + 6 * c, 48 + 6 * s_], [48 + 40 * c, 48 + 40 * s_]],
                        "width": 1.3, "color": [20, 30, 90]})
        ops += [{"op": "ellipse", "cx": 20.3, "cy": 75.6, "rx": 9.2, "ry": 6.1, "color": [200, 40, 40]},
                {"op": "poly", "pts": [[60, 70], [90.5, 76.2], [70.3, 93.1]], "color": [30, 140, 60]},
                {"op": "text", "x": 4.4, "y": 4.7, "size": 9, "text": "XYZ WAVE", "color": [0, 0, 0]}]
        scene = {"w": 96, "h": 96, "ops": ops}
        spec = {"v": 0, "regions": [{"name": "text:label", "rect": [3, 3, 80, 14], "kind": "text"}]}
        a = raster.render(scene, "grid4")
        for aa in ("rooks8", "grid8"):
            v = compare.compare(a, raster.render(scene, aa), spec)
            self.assertEqual(v["status"], "pass", compare.summary(v))
        moved = dict(scene, ops=[dict(o, y=o["y"] + 1) if o["op"] == "text" else o for o in ops])
        v = compare.compare(a, raster.render(moved, "rooks8"), spec)
        self.assertEqual(v["failed"], ["text:label"])

    def test_committed_regions_match_demo(self):
        self.assertEqual(_load(os.path.join(HERE, "vectors", "demo-regions.json")), self.ref["regions"])

    def test_size_mismatch(self):
        v = compare.compare(self.exp, png.Image(10, 10))
        self.assertEqual((v["status"], v["reason"]), ("fail", "size_mismatch"))

    def test_region_order_later_wins(self):
        img = self.exp.copy()
        img.set(5, 140, (0, 0, 0, 255))
        spec = {"v": 0, "regions": [{"name": "outer", "rect": [0, 130, 20, 20]},
                                    {"name": "inner", "rect": [4, 139, 3, 3]}]}
        v = compare.compare(self.exp, img, spec)
        self.assertEqual(v["failed"], ["inner"])
        spec["regions"][1]["kind"] = "ignore"
        self.assertEqual(compare.compare(self.exp, img, spec)["status"], "pass")

    def test_max_bad_budget(self):
        img = self.exp.copy()
        img.set(5, 140, (0, 0, 0, 255))
        self.assertEqual(compare.compare(self.exp, img, {"v": 0, "defaults": {"max_bad": 1}})["status"], "pass")
        self.assertEqual(compare.compare(self.exp, img, {"v": 0})["failed"], ["(background)"])

    def test_spec_errors(self):
        for bad in ({"v": 1}, {"v": 0, "defaults": {"gamma": 1}},
                    {"v": 0, "regions": [{"name": "a", "rect": [0, 0, 1]}]},
                    {"v": 0, "regions": [{"name": "a", "rect": [0, 0, 1, 1], "kind": "fuzzy"}]},
                    {"v": 0, "regions": [{"name": "a", "rect": [0, 0, 1, 1]}, {"name": "a", "rect": [0, 0, 1, 1]}]},
                    {"v": 0, "regions": [{"name": "a", "rect": [0, 0, 1, 1], "weight": 2}]}):
            with self.assertRaises(compare.SpecError, msg=bad):
                compare.load_spec(bad)

    def test_cli_and_diff(self):
        with tempfile.TemporaryDirectory() as d:
            e, a, s, o = (os.path.join(d, n) for n in ("e.png", "a.png", "s.json", "v.json"))
            png.write(e, self.exp)
            png.write(a, raster.render(demo.build({"label": {"ok": "QK"}})["scene"], "rooks8"))
            with open(s, "w") as f:
                json.dump(self.ref["regions"], f)
            self.assertEqual(compare.main([e, a, "--regions", s, "--out", o, "--diff", os.path.join(d, "d.png")]), 1)
            self.assertEqual(_load(o)["failed"], ["text:ok"])
            self.assertEqual(compare.main([e, e]), 0)
            self.assertEqual(compare.main([e, os.path.join(d, "nope.png")]), 2)


class AXDiffTest(unittest.TestCase):
    def setUp(self):
        self.ref = demo.build({})["ax"]

    def test_same(self):
        self.assertEqual(axdiff.diff(self.ref, demo.build({})["ax"]), [])

    def test_missing_named(self):
        d = axdiff.diff(self.ref, demo.build({"omit": {"ok"}})["ax"])
        self.assertEqual(d, [{"kind": "missing", "path": "window[main]/button[ok]", "node": "button[ok]", "region": "button:ok"}])

    def test_attr_frame_extra_order(self):
        act = json.loads(json.dumps(self.ref))
        kids = act["children"]
        kids[0]["enabled"] = False
        kids[1]["frame"][1] += 3
        kids.append({"role": "button", "id": "help", "title": "HELP"})
        kids[2], kids[3] = kids[3], kids[2]
        kinds = sorted(x["kind"] for x in axdiff.diff(self.ref, act))
        self.assertEqual(kinds, ["attr", "extra", "frame", "order"])
        kids[1]["frame"][1] -= 2  # within 1 px tolerance
        self.assertNotIn("frame", [x["kind"] for x in axdiff.diff(self.ref, act)])

    def test_bad_tree(self):
        with self.assertRaises(axdiff.TreeError):
            axdiff.diff(self.ref, {"role": "window", "children": [{"title": "x"}]})


class ScriptTest(unittest.TestCase):
    def test_valid_and_hash_stable(self):
        inputscript.check(SCRIPT)
        reordered = json.loads(json.dumps(SCRIPT), object_pairs_hook=lambda p: dict(reversed(p)))
        self.assertEqual(inputscript.script_sha256(SCRIPT), inputscript.script_sha256(reordered))

    def test_bad_scripts(self):
        for c in _load(os.path.join(HERE, "vectors", "bad-scripts.json"))["cases"]:
            s = dict(SCRIPT, steps=c["steps"])
            with self.assertRaises(inputscript.ScriptError, msg=c["id"]) as cm:
                inputscript.check(s)
            self.assertIn(c["expect"], str(cm.exception), c["id"])

    def test_selectors(self):
        t = demo.build({"checked": True})["ax"]
        self.assertEqual(len(inputscript.select(t, "window[main]/button")), 3)
        self.assertEqual(len(inputscript.select(t, "**/button[OK]")), 1)  # title works as key
        self.assertEqual(inputscript.select(t, "window[other]/button"), [])
        self.assertTrue(inputscript.holds(t, {"attr": "**/checkbox[save]", "name": "value", "equals": 1}))
        self.assertTrue(inputscript.holds(t, {"all": [{"exists": "*/button[ok]"}, {"not": {"exists": "**/slider"}}]}))
        self.assertTrue(inputscript.holds(t, {"any": [{"absent": "**/button[ok]"}, {"absent": "**/menu"}]}))


class ReplayTest(unittest.TestCase):
    def run_script(self, script, backend):
        d = tempfile.mkdtemp()
        return d, inputscript.replay(script, backend, os.path.join(d, "run"))

    def test_two_runners_grade_pass(self):
        d1, t1 = self.run_script(SCRIPT, FakeDemo(aa="grid4"))
        d2, t2 = self.run_script(SCRIPT, FakeDemo(aa="rooks8"))
        self.assertEqual((t1["status"], t2["status"]), ("pass", "pass"))
        waited = [s for s in t1["steps"] if s["op"] == "wait" and s["waited_ms"] >= 100]
        self.assertTrue(waited, "the OK wait must actually wait for the delayed AX change")
        g = inputscript.grade(os.path.join(d1, "run"), os.path.join(d2, "run"), demo.build({})["regions"])
        self.assertEqual(g["status"], "pass", g)

    def test_grade_names_region_and_node(self):
        d1, _ = self.run_script(SCRIPT, FakeDemo())
        d2, t2 = self.run_script(SCRIPT, FakeDemo(aa="grid8", perturb={"label": {"cancel": "CANCFL"}}))
        self.assertEqual(t2["status"], "pass")
        g = inputscript.grade(os.path.join(d1, "run"), os.path.join(d2, "run"), demo.build({})["regions"])
        self.assertEqual(g["status"], "fail")
        self.assertEqual({c["capture"]: c["failed_regions"] for c in g["captures"]},
                         {"initial": ["text:cancel"], "filled": ["text:cancel"], "done": ["text:cancel"]})

    def test_missing_control_times_out(self):
        _, t = self.run_script(SCRIPT, FakeDemo(perturb={"omit": {"ok"}}))
        self.assertEqual(t["status"], "fail")
        self.assertEqual((t["steps"][-1]["i"], t["steps"][-1]["status"]), (0, "timeout"))

    def test_without_wait_capture_differs(self):
        # dropping the last wait captures before the delayed change: grading must catch it
        s = json.loads(json.dumps(SCRIPT))
        del s["steps"][-2]
        d1, _ = self.run_script(SCRIPT, FakeDemo())
        d2, _ = self.run_script(s, FakeDemo())
        g = inputscript.grade(os.path.join(d1, "run"), os.path.join(d2, "run"), demo.build({})["regions"])
        kinds = {p["kind"] for p in g["problems"]}
        self.assertIn("script_mismatch", kinds)
        done = next(c for c in g["captures"] if c["capture"] == "done")
        self.assertEqual(done["pixels"], "fail")
        self.assertIn(("attr", "window[main]/statictext[status]", "CLICKED", "READY"),
                      [(x["kind"], x["path"], x.get("expected"), x.get("actual")) for x in done["ax_diffs"]])
        self.assertIn("statictext:status", done["failed_regions"])

    def test_runner_error_recorded(self):
        class Broken(FakeDemo):
            def text(self, text):
                raise RuntimeError("keyboard gone")
        _, t = self.run_script(SCRIPT, Broken())
        self.assertEqual(t["status"], "error")
        self.assertIn("keyboard gone", t["steps"][-1]["error"])

    def test_refuses_stale_run_dir(self):
        d, _ = self.run_script(SCRIPT, FakeDemo())
        with self.assertRaises(inputscript.ScriptError):
            inputscript.replay(SCRIPT, FakeDemo(), os.path.join(d, "run"))


if __name__ == "__main__":
    unittest.main()
