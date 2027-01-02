"""H04 tests: routing, gates, harness verdicts and negative controls (offline)."""
import json
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(ROOT, "tools"))
import harness  # noqa: E402
import imports  # noqa: E402
from macho import Reject  # noqa: E402
import acquire  # noqa: E402

INV = json.load(open(os.path.join(ROOT, "inventory", "textmate.json")))


def rules():
    return imports.compile_rules(imports.load("routing.json"), imports.known_tickets())


class Routing(unittest.TestCase):
    def test_committed_inventory_reroutes_identically(self):
        raw = [{"lib": s["lib"], "name": s["name"], "weak": s["weak"]} for s in INV["symbols"]]
        # short() is idempotent on short names, so committed symbols route again.
        again = imports.route(raw, rules())
        self.assertEqual([(r["ticket"], r["group"]) for r in again],
                         [(s["ticket"], s["group"]) for s in INV["symbols"]])
        self.assertEqual(len(again), INV["imports"])

    def test_five_groups_present(self):
        for g in ("objc", "foundation", "appkit", "text", "compositor"):
            self.assertIn(g, INV["groups"], g)

    def test_every_child_is_used(self):
        used = set(INV["tickets"]) | {t for i in INV["on_demand_images"].values() for t in i["tickets"]}
        for c in imports.load("children.json")["proposed"]:
            self.assertIn(c["id"], used, f"{c['id']} routes nothing")

    def test_negative_unknown_framework_is_unrouted(self):
        bad = [{"lib": "/System/Library/Frameworks/TirolNoSuch.framework/TirolNoSuch", "name": "_TNSFoo", "weak": False}]
        with self.assertRaises(Reject) as cm:
            imports.route(bad, rules())
        self.assertEqual(cm.exception.code, "UNROUTED")

    def test_negative_rule_naming_unknown_ticket(self):
        r = {"rules": [{"lib": "AppKit", "re": ".", "ticket": "ZZ99", "group": "appkit"}]}
        with self.assertRaises(Reject) as cm:
            imports.compile_rules(r, imports.known_tickets())
        self.assertEqual(cm.exception.code, "UNKNOWN_TICKET")

    def test_short_names(self):
        self.assertEqual(imports.short("/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit"), "AppKit")
        self.assertEqual(imports.short("/usr/lib/libobjc.A.dylib"), "libobjc.A.dylib")
        self.assertEqual(imports.bare("_OBJC_CLASS_$_NSWindow"), "NSWindow")


class Gates(unittest.TestCase):
    def test_textmate_needs_no_metal_swiftui_or_acceleration(self):
        for g in ("metal", "swiftui", "hardware_acceleration"):
            self.assertFalse(INV["gates"][g]["required"], g)

    def test_negative_metal_import_flips_gate(self):
        im = {"x": {"dylibs": [{"name": "/System/Library/Frameworks/Metal.framework/Versions/A/Metal"}],
                    "imports": [{"lib": "/System/Library/Frameworks/Metal.framework/Versions/A/Metal",
                                 "name": "_MTLCreateSystemDefaultDevice", "weak": False}]}}
        g = imports.gates(im)
        self.assertTrue(g["metal"]["required"])
        self.assertTrue(g["hardware_acceleration"]["required"])
        self.assertFalse(g["swiftui"]["required"])


class Pin(unittest.TestCase):
    def test_negative_wrong_hash_rejected(self):
        with tempfile.NamedTemporaryFile(suffix=".tbz") as f:
            f.write(b"not textmate")
            f.flush()
            entry = imports.corpus_entry(imports.load("app.json")["app"])
            with self.assertRaises(Reject) as cm:
                acquire.verify(entry, f.name)
            self.assertEqual(cm.exception.code, "BAD_HASH")

    def test_negative_app_json_pin_must_match_e01(self):
        cfg = dict(imports.load("app.json")["app"], sha256="0" * 64)
        with self.assertRaises(Reject) as cm:
            imports.corpus_entry(cfg)
        self.assertEqual(cm.exception.code, "BAD_HASH")


class Harness(unittest.TestCase):
    def grade(self, mutate=None, repeat=1, ref=None):
        return harness.grade(harness.run("model", repeat, mutate), ref or harness.reference())["verdict"]

    def recorded(self):
        exp = harness.expected(harness.app_cfg())
        return {"status": "recorded", "steps": exp}

    def test_clean_model_is_blocked_never_pass(self):
        self.assertEqual(self.grade(), "blocked")
        self.assertEqual(self.grade(ref=self.recorded()), "blocked")

    def test_negative_mutations_fail(self):
        for m in ("drop-key", "stale-reopen", "bad-exit"):
            self.assertEqual(self.grade(m), "fail", m)

    def test_trap_is_unsupported(self):
        self.assertEqual(self.grade("trap"), "unsupported")

    def test_disagreeing_repeats_are_flaky(self):
        self.assertEqual(self.grade("flaky", repeat=2), "flaky")

    def test_mac_reference_mismatch_fails(self):
        ref = self.recorded()
        ref["steps"]["launch"] = {"front_title": "Untitled"}
        self.assertEqual(self.grade(ref=ref), "fail")

    def test_guest_pass_needs_recorded_reference_and_pinned_app(self):
        obs = harness.run("model")[0]
        obs["guest"], obs["app_sha256"] = True, harness.app_cfg()["app"]["sha256"]
        self.assertEqual(harness.grade([obs], harness.reference())["verdict"], "blocked")
        self.assertEqual(harness.grade([obs], self.recorded())["verdict"], "pass")
        obs["app_sha256"] = "1" * 64
        self.assertEqual(harness.grade([obs], self.recorded())["verdict"], "fail")

    def test_committed_reference_is_a_stub(self):
        self.assertNotEqual(harness.reference()["status"], "recorded")

    def test_tirol_target_reports_first_cause(self):
        with tempfile.TemporaryDirectory() as d:
            obs = harness.run("tirol", sysroot=d)[0]
        self.assertFalse(obs["guest"])
        self.assertEqual(len(obs["missing"]), len(INV["linked"]))
        self.assertIn("guest sysroot lacks", obs["blocked"])
        self.assertEqual(harness.grade([obs], harness.reference())["verdict"], "blocked")

    def test_tirol_full_sysroot_moves_cause_to_display_path(self):
        with tempfile.TemporaryDirectory() as d:
            for n in INV["linked"]:
                p = os.path.join(d, n.lstrip("/"))
                os.makedirs(os.path.dirname(p), exist_ok=True)
                open(p, "w").close()
            obs = harness.run("tirol", sysroot=d)[0]
        self.assertEqual(obs["missing"], [])
        self.assertNotIn("sysroot", obs["blocked"])


if __name__ == "__main__":
    unittest.main()
