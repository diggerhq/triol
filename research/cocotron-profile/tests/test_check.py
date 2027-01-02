"""Offline tamper tests for tools/check.py verify."""
import copy, json, os, sys, unittest

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(HERE, "tools"))
import check  # noqa: E402


class Verify(unittest.TestCase):
    def setUp(self):
        self.d = check.load(check.DECLS)
        with open(check.header_path(self.d)) as f:
            self.h = f.read()
        self.r = check.load(check.REPORT)

    def errs(self, d=None, h=None, r=None):
        return check.verify(d or self.d, self.h if h is None else h, self.r if r is None else r)

    def test_committed_ok(self):
        self.assertEqual(self.errs(), [])

    def test_each_declaration_removed_from_header_rejected(self):
        for x in self.d["declarations"]:
            e = self.errs(h=check.without(self.h, x["name"]))
            self.assertIn("REJECT header: %s declared on 0 lines, want 1" % x["name"], e)

    def test_unlisted_declaration_rejected(self):
        e = self.errs(h=self.h + "#define X 1 /* decl: X */\n")
        self.assertIn("REJECT header: X supplied but not listed in declarations.json", e)

    def test_declaration_without_fact_rejected(self):
        d = copy.deepcopy(self.d)
        d["declarations"][0]["facts"] = []
        self.assertTrue(any("no source fact" in e for e in self.errs(d=d)))

    def test_needs_mismatch_rejected(self):
        d = copy.deepcopy(self.d)
        d["needs"]["AppKit/NSAccessibilityServer.m"].pop()
        self.assertIn("REJECT needs: does not match the users of the declarations", self.errs(d=d))

    def test_negative_that_compiles_rejected(self):
        r = copy.deepcopy(self.r)
        r["negatives"]["NIBDEBUG"]["AppKit/nib.subproj/NSNib.m"] = {"status": "ok", "error": ""}
        self.assertTrue(any(e.startswith("REJECT report: without NIBDEBUG, AppKit/nib.subproj/NSNib.m gave ok")
                            for e in self.errs(r=r)))

    def test_negative_wrong_error_rejected(self):
        r = copy.deepcopy(self.r)
        n = "NSWindowWillOrderOffScreenNotification"
        r["negatives"][n]["AppKit/NSAccessibilityServer.m"]["error"] = "error: something else"
        self.assertTrue(any("without %s" % n in e for e in self.errs(r=r)))

    def test_positive_failure_rejected(self):
        r = copy.deepcopy(self.r)
        r["files"]["AppKit/NSAccessibilityServer.m"]["positive"] = "fail"
        self.assertIn("REJECT report: AppKit/NSAccessibilityServer.m positive fail, want ok", self.errs(r=r))

    def test_baseline_passing_rejected(self):
        r = copy.deepcopy(self.r)
        r["files"]["AppKit/nib.subproj/NSNib.m"]["baseline"] = "ok"
        self.assertTrue(any("baseline ok, want fail" in e for e in self.errs(r=r)))

    def test_regression_in_full_rebuild_rejected(self):
        r = copy.deepcopy(self.r)
        r["full"]["ok_to_fail"] = ["AppKit/NSWindow.m"]
        self.assertIn("REJECT report: header breaks AppKit/NSWindow.m", self.errs(r=r))

    def test_report_facts_edited_rejected(self):
        r = copy.deepcopy(self.r)
        r["declarations"][1]["facts"] = ["made up"]
        self.assertIn("REJECT report: declarations differ from declarations.json", self.errs(r=r))

    def test_without_removes_one_line(self):
        for x in self.d["declarations"]:
            self.assertEqual(len(check.without(self.h, x["name"]).splitlines()), len(self.h.splitlines()) - 1)


if __name__ == "__main__":
    unittest.main()
