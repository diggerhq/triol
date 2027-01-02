import copy, json, os, sys, tempfile, unittest

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(HERE, "tools"))
import check, measure  # noqa: E402

RES = os.path.join(HERE, "results")


class Committed(unittest.TestCase):
    def test_committed_summary_reproduces(self):
        self.assertEqual(check.verify(os.path.join(RES, "build-files.tsv"), os.path.join(RES, "summary.json")), [])

    def test_shim_declares_only_the_hook(self):
        self.assertEqual(measure.shim_hooks(check.SHIM), ["__NSInitializeProcess"])


class Tamper(unittest.TestCase):
    """Negative control: edited numbers the script does not reproduce are rejected."""

    def edited(self, fn, build=None):
        with open(os.path.join(RES, "summary.json")) as f:
            s = json.load(f)
        fn(s)
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "summary.json")
            with open(p, "w") as f:
                json.dump(s, f)
            return check.verify(build or os.path.join(RES, "build-files.tsv"), p)

    def test_edited_class_count_rejected(self):
        def bump(s):
            s["subsystems"]["app_event"]["classes_defined"] += 1
        errs = self.edited(bump)
        self.assertTrue(any(e.startswith("REJECT /subsystems/app_event/classes_defined") for e in errs), errs)

    def test_edited_demand_coverage_rejected(self):
        def bump(s):
            s["subsystems"]["text"]["demanded_classes_defined"] = s["subsystems"]["text"]["demanded_classes"]
        self.assertTrue(any("/subsystems/text/demanded_classes_defined" in e for e in self.edited(bump)))

    def test_edited_total_rejected(self):
        def bump(s):
            s["total"]["files_ok"] -= 1
        self.assertTrue(any("/total/files_ok" in e for e in self.edited(bump)))

    def test_failed_core_file_rejected(self):
        with open(os.path.join(RES, "build-files.tsv")) as f:
            lines = f.readlines()
        out = []
        for l in lines:
            c = l.split("\t")
            if c[0] == "AppKit/NSApplication.m":
                c[2], c[4], c[5] = "fail", "-", "-\n"
                c[3] = "error: x"
            out.append("\t".join(c))
        with tempfile.TemporaryDirectory() as d:
            b = os.path.join(d, "b.tsv")
            with open(b, "w") as f:
                f.writelines(out)
            errs = self.edited(lambda s: None, build=b)
        self.assertTrue(any(e.startswith("REJECT positive: AppKit/NSApplication.m") for e in errs), errs)
        self.assertTrue(any("/subsystems/app_event/files_ok" in e for e in errs), errs)


class Rules(unittest.TestCase):
    def test_classes(self):
        with open(os.path.join(HERE, "subsystems.json")) as f:
            r = json.load(f)
        want = {"NSApplication": "app_event", "NSEvent": "app_event", "NSWindow": "windows_views",
                "NSScrollView": "windows_views", "NSButton": "controls", "NSTextField": "controls",
                "NSTextView": "text", "NSFont": "text", "NSMenuItem": "menus", "NSStatusBar": "menus",
                "NSColor": "other", "NSWorkspace": "other"}
        self.assertEqual({c: measure.classify_class(c, r) for c in want}, want)
        self.assertEqual(measure.classify_file("AppKit/NSMenu.subproj/NSMenuView.m", r), "menus")
        self.assertEqual(measure.classify_file("AppKit/NSEvent.subproj/NSEvent_mouse.m", r), "app_event")


if __name__ == "__main__":
    unittest.main()
