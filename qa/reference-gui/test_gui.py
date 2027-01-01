"""E02 self-tests on any host: the harness against the fake probe (test configuration only)."""
from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import gui  # noqa: E402
from fake_probe import FakeProbe  # noqa: E402

SCRIPT = HERE / "scripts" / "standin.json"
REGIONS = json.loads((HERE / "scripts" / "standin-regions.json").read_text())
APP_PLIST = HERE / "standin" / "Info.plist"


def fake_app(root: Path) -> Path:
    """A bundle layout with the real Info.plist and placeholder executable bytes (never run)."""
    app = root / "TirolStandin.app"
    (app / "Contents" / "MacOS").mkdir(parents=True)
    shutil.copyfile(APP_PLIST, app / "Contents" / "Info.plist")
    (app / "Contents" / "MacOS" / "standin").write_bytes(b"test configuration: not a Mach-O")
    return app


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="e02-test-"))
        self.app = fake_app(self.tmp)

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def run_capture(self, name, skip=None, text_mode="unicode", **model):
        sock = str(self.tmp / f"{name}.sock")
        fp = FakeProbe(sock, **model)
        rec = gui.capture(SCRIPT, self.app, self.tmp / name, probe_socket=sock, skip=skip, text_mode=text_mode)
        fp.thread.join(5)
        return rec, fp


class Capture(Base):
    def test_positive_two_runs_match(self):
        ra, _ = self.run_capture("a")
        rb, _ = self.run_capture("b")
        self.assertEqual(ra["transcript"]["status"], "pass")
        self.assertEqual([c["name"] for c in ra["captures"]], ["initial", "filled", "done"])
        res = gui.compare(self.tmp / "a", self.tmp / "b", REGIONS)
        self.assertEqual(res["status"], "pass", res)
        self.assertIsNone(res["first_divergent_checkpoint"])

    def test_record_contents(self):
        rec, fp = self.run_capture("a")
        out = bytes.fromhex(rec["outcome"]["stdout_hex"])
        self.assertEqual(out, b"ready\nok name=Ada Lovelace save=1 progress=50\nbye\n")
        self.assertEqual([e["path"] for e in rec["outcome"]["file_effects"]], ["result.txt"])
        self.assertEqual(bytes.fromhex(rec["outcome"]["file_bytes_hex"]["result.txt"]),
                         b"name=Ada Lovelace\nprogress=50\n")
        self.assertEqual(rec["outcome"]["exit"], 0)
        self.assertEqual(rec["artifact"]["args"], [])  # argument defaults would be NSLogged to stderr
        self.assertEqual(rec["outcome"]["stderr_hex"], "")
        self.assertEqual(rec["outcome"]["quit"], "quit")
        # Linux host: never native
        self.assertEqual(rec["capture"]["native_status"], "pending")
        # pointer coordinates went out in screen points: viewport + window origin + title bar
        clicks = [r for r in fp.log if r["op"] == "pointer"]
        self.assertEqual((clicks[0]["x"], clicks[0]["y"]), (80 + 195, 105 + 28 + 31))
        # chrome dropped, frames in viewport points
        ax = json.loads((self.tmp / "a" / "captures" / "done.ax.json").read_text())
        ids = [c.get("id") for c in ax["children"]]
        self.assertNotIn(None, ids)
        ok = next(c for c in ax["children"] if c["id"] == "ok")
        self.assertEqual(ok["frame"], [220, 154, 80, 32])
        self.assertEqual(next(c for c in ax["children"] if c["id"] == "progress")["value"], 50)

    def test_settle_waits_for_a_stable_frame(self):
        self.run_capture("a")
        t = json.loads((self.tmp / "a" / "transcript.json").read_text())
        frames = [s["frames"] for s in t["runner"]["settle"]]
        self.assertTrue(all(f >= 2 for f in frames))
        self.assertGreater(max(frames), 2)  # the fake's in-between frame was skipped

    def test_negative_skipped_click_differs_at_next_checkpoint(self):
        self.run_capture("a")
        rec, _ = self.run_capture("skip", skip=2)  # the Save checkbox
        self.assertEqual(rec["script"]["skipped"]["next_checkpoint"], "filled")
        res = gui.compare(self.tmp / "a", self.tmp / "skip", REGIONS)
        self.assertEqual(res["status"], "fail")
        self.assertEqual(res["first_divergent_checkpoint"], "filled")
        filled = next(c for c in res["grade"]["captures"] if c["capture"] == "filled")
        self.assertIn("checkbox:save", filled["failed_regions"])
        self.assertTrue(any(d["path"].endswith("checkbox[save]") for d in filled["ax_diffs"]))
        initial = next(c for c in res["grade"]["captures"] if c["capture"] == "initial")
        self.assertEqual((initial["pixels"], initial["ax"]), ("pass", "pass"))
        self.assertIn("file_effects", res["outcome_differs"])

    def test_negative_each_click(self):
        self.run_capture("a")
        for k, expect in ((1, "filled"), (3, "done")):
            rec, _ = self.run_capture(f"skip{k}", skip=k)
            res = gui.compare(self.tmp / "a", self.tmp / f"skip{k}", REGIONS)
            self.assertEqual(res["status"], "fail")
            self.assertEqual(res["first_divergent_checkpoint"], expect, k)

    def test_outcome_difference_alone_fails(self):
        self.run_capture("a")
        self.run_capture("b")
        p = self.tmp / "b" / "record.json"
        r = json.loads(p.read_text())
        r["outcome"]["stdout_hex"] += "00"
        p.write_text(json.dumps(r))
        res = gui.compare(self.tmp / "a", self.tmp / "b", REGIONS)
        self.assertEqual((res["status"], res["outcome_differs"]), ("fail", ["stdout_hex"]))

    def test_activation_request_ignored_falls_back_to_title_click(self):
        rec, fp = self.run_capture("a", activate_works=False)
        self.assertEqual(rec["transcript"]["status"], "pass")
        self.assertEqual(rec["capture"]["activation"], {"method": "title-click", "active": True})
        click = next(r for r in fp.log if r["op"] == "pointer")
        self.assertEqual((click["x"], click["y"]), (80 + 160, 105 + 14))  # middle of the title bar
        self.run_capture("b")
        self.assertEqual(gui.compare(self.tmp / "a", self.tmp / "b", REGIONS)["status"], "pass")

    def test_failed_run_leaves_a_diagnosis(self):
        rec, _ = self.run_capture("u", unicode_works=False)
        self.assertEqual(rec["transcript"]["status"], "fail")
        d = json.loads((self.tmp / "u" / "diagnosis.json").read_text())
        self.assertTrue(d["front"]["target_active"])
        self.assertEqual(d["front"]["target_focused"]["value"], "")
        self.assertIn("windows", d["ax"])
        man = gui.publish(self.tmp / "u", self.tmp / "pub")
        self.assertTrue((self.tmp / "pub" / "diagnosis.json").exists())
        self.assertEqual(len(man["files"]), 1)  # only "initial" was captured

    def test_keys_text_mode(self):
        rec, fp = self.run_capture("k", text_mode="keys", unicode_works=False)
        self.assertEqual(rec["transcript"]["status"], "pass")
        self.assertEqual(rec["capture"]["text_mode"], "keys")
        self.assertEqual(next(r for r in fp.log if r["op"] == "text")["mode"], "keys")

    def test_refuses_nonempty_run_dir(self):
        (self.tmp / "a").mkdir()
        (self.tmp / "a" / "x").write_text("x")
        with self.assertRaises(gui.HarnessError):
            gui.capture(SCRIPT, self.app, self.tmp / "a", probe_socket=str(self.tmp / "none.sock"))


class Publish(Base):
    def test_publish_keeps_pngs_out(self):
        self.run_capture("a")
        man = gui.publish(self.tmp / "a", self.tmp / "pub")
        self.assertEqual(len(man["files"]), 3)
        for f in man["files"]:
            self.assertEqual(f["key"], f"E02/{f['sha256']}")
            self.assertEqual(f["store"], "tirol-reference")
        names = sorted(p.name for p in (self.tmp / "pub").rglob("*") if p.is_file())
        self.assertFalse([n for n in names if n.endswith(".png")])
        self.assertIn("record.json", names)

    def test_publish_rejects_tampered_png(self):
        self.run_capture("a")
        (self.tmp / "a" / "captures" / "done.png").write_bytes(b"\x89PNG tampered")
        with self.assertRaises(gui.HarnessError):
            gui.publish(self.tmp / "a", self.tmp / "pub")


class Records(unittest.TestCase):
    def rec(self, host, status):
        return {"v": 0, "kind": gui.KIND, "artifact": {}, "script": {}, "transcript": {}, "captures": [],
                "outcome": {"stdout_hex": "", "stderr_hex": ""},
                "capture": {"host": host, "native_status": status}}

    def test_native_label_must_follow_host(self):
        linux = {"os": "linux", "arch": "aarch64"}
        gui.validate(self.rec(linux, "pending"))
        with self.assertRaises(gui.HarnessError):
            gui.validate(self.rec(linux, "native"))
        mac = {"os": "darwin", "arch": "arm64", "translated": "0"}
        with self.assertRaises(gui.HarnessError):  # native without product/build/model
            gui.validate(self.rec(mac, "native"))
        mac.update(product_version="15.0", build_version="24A335", hw_model="VirtualMac2,1")
        gui.validate(self.rec(mac, "native"))
        with self.assertRaises(gui.HarnessError):  # translated is never native
            gui.validate(self.rec(dict(mac, translated="1"), "native"))


class Units(unittest.TestCase):
    def test_skip_click_drops_click_and_its_wait(self):
        s = json.loads(SCRIPT.read_text())
        m, info = gui.skip_click(s, 2)
        self.assertEqual(len(m["steps"]), len(s["steps"]) - 2)
        self.assertEqual(info["dropped_steps"], [6, 7])
        with self.assertRaises(gui.HarnessError):
            gui.skip_click(s, 9)

    def test_to_e03(self):
        raw = {"role": "AXWindow", "identifier": "main", "frame": [10, 20, 100, 50], "children": [
            {"role": "AXButton", "subrole": "AXCloseButton", "frame": [11, 21, 5, 5]},
            {"role": "AXCheckBox", "identifier": "c", "title": "", "value": 1.0, "frame": [15, 45, 10, 10],
             "enabled": 1}]}
        t = gui.main_window([raw], (10, 40))
        self.assertEqual(t, {"role": "window", "id": "main", "frame": [0, -20, 100, 50], "children": [
            {"role": "checkbox", "id": "c", "value": 1, "frame": [5, 5, 10, 10], "enabled": True}]})

    def test_viewport_must_fit(self):
        with self.assertRaises(gui.HarnessError):
            gui.ProbeBackend(None, 1, {"id": 1, "bounds": [0, 0, 300, 228]}, {"w": 320, "h": 200}, {})
        with self.assertRaises(gui.HarnessError):
            gui.ProbeBackend(None, 1, {"id": 1, "bounds": [0, 0, 320, 228]}, {"w": 320, "h": 200, "scale": 2}, {})


if __name__ == "__main__":
    unittest.main()
