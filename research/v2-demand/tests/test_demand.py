"""Offline tests for E04 on a synthetic three-app corpus in E01's format."""
import hashlib
import json
import os
import sys
import tempfile
import unittest
from unittest.mock import patch

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(HERE, "tools"))
import control  # noqa: E402
import demand  # noqa: E402
import recount  # noqa: E402

FOUNDATION = "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation"
APPKIT = "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit"
LIBSYSTEM = "/usr/lib/libSystem.B.dylib"
PRIVATE = "@rpath/Own.framework/Versions/A/Own"


def image(imports, selectors, dylibs):
    return {"role": "executable", "filetype": "execute", "arches": ["arm64"], "minos": "13.0.0",
            "dylibs": dylibs, "imports": [{"lib": l, "name": n, "weak": False} for l, n in imports],
            "selectors": selectors}


def sysdylib(name):
    return {"name": name, "kind": "load", "compat": "1.0.0", "current": "1.0.0", "resolved": ["system", name]}


OWN = {"name": PRIVATE, "kind": "load", "compat": "1.0.0", "current": "1.0.0",
       "resolved": ["embedded", "Contents/Frameworks/Own.framework/Versions/A/Own"]}

APPS = {
    "one": image([(FOUNDATION, "_OBJC_CLASS_$_NSString"), (LIBSYSTEM, "_malloc"), (APPKIT, "_OBJC_CLASS_$_NSMenu"),
                  (PRIVATE, "_OwnThing")],
                 ["init", "length"], [sysdylib(FOUNDATION), sysdylib(LIBSYSTEM), sysdylib(APPKIT), OWN]),
    "two": image([(FOUNDATION, "_OBJC_CLASS_$_NSString"), (LIBSYSTEM, "_malloc"), (LIBSYSTEM, "_pthread_create")],
                 ["init"], [sysdylib(FOUNDATION), sysdylib(LIBSYSTEM)]),
    "three": image([(FOUNDATION, "_OBJC_CLASS_$_NSString"), (APPKIT, "_OBJC_CLASS_$_NSTableView"),
                    ("@weak-lookup", "__Znwm")],
                   ["init", "reloadData"], [sysdylib(FOUNDATION), sysdylib(APPKIT)]),
}


def fixture(tmp, tamper=None):
    e01 = os.path.join(tmp, "e01")
    det = os.path.join(tmp, "detail")
    os.makedirs(os.path.join(e01, "inventory"))
    os.makedirs(det)
    corpus = {"v": 0, "apps": [{"id": k, "kind": "app"} for k in APPS]}
    json.dump(corpus, open(os.path.join(e01, "corpus.json"), "w"))
    for k, im in APPS.items():
        d = {"images": {"Contents/MacOS/x": im}, "summary_sha256": "0" * 64}
        with open(os.path.join(det, f"{k}.binds.json"), "w") as f:
            json.dump({"Contents/MacOS/x": [item["name"] for item in im["imports"]]}, f)
        h = hashlib.sha256(demand.canon(d)).hexdigest()
        if tamper == k:
            d["images"]["Contents/MacOS/x"]["imports"].append({"lib": LIBSYSTEM, "name": "_extra", "weak": False})
        json.dump({"id": k, "detail_sha256": h, "eligible_gates": ["G9"]}, open(os.path.join(e01, "inventory", f"{k}.json"), "w"))
        json.dump(d, open(os.path.join(det, f"{k}.detail.json"), "w"))
    return e01, det


def rows(files):
    out = {}
    for line in files["matrix.tsv"].splitlines()[1:]:
        n, o, k, lib, sym, ids = line.split("\t")
        out[sym] = (int(n), o, k, ids.split(","))
    return out


class Matrix(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.e01, self.det = fixture(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def build(self, exclude=()):
        return demand.build(demand.load(self.e01, self.det, exclude), demand.Owners())

    def test_counts_owners_and_apps(self):
        r = rows(self.build())
        self.assertEqual(r["_OBJC_CLASS_$_NSString"], (3, "N02", "objc_class", ["one", "two", "three"]))
        self.assertEqual(r["_malloc"][:2], (2, "L07"))
        self.assertEqual(r["_pthread_create"][:2], (1, "L06"))
        self.assertEqual(r["_OBJC_CLASS_$_NSMenu"][1], "U06")
        self.assertEqual(r["_OBJC_CLASS_$_NSTableView"][1], "U05")
        self.assertEqual(r["__Znwm"][1], "L02")

    def test_undefined_only_not_ranked(self):
        with open(os.path.join(self.det, "one.binds.json"), "w") as f:
            json.dump({"Contents/MacOS/x": ["_OBJC_CLASS_$_NSMenu"]}, f)
        result = self.build()
        self.assertEqual(rows(result)["_malloc"][0], 1)
        self.assertIn(f"one\t{LIBSYSTEM}\t_malloc\n", result["undefined-only.tsv"])

    def test_recount_rejects_inflated_cells(self):
        matrix = os.path.join(self.tmp.name, "matrix.tsv")
        def check(ids):
            with open(matrix, "w") as f:
                f.write("header\n")
                for sym, group in zip(("_x", "_y"), ids):
                    f.write(f"{len(group)}\tL05\tc\t{LIBSYSTEM}\t{sym}\t{','.join(group)}\n")
            x, y = (LIBSYSTEM, "_x"), (LIBSYSTEM, "_y")
            with patch.object(recount, "recount_app", side_effect=[({x}, {y}), ({y}, {x})]):
                return recount.main(["recount", "--e01", self.e01, "--exclude", "three", "--matrix", matrix])
        self.assertEqual(check([["one"], ["two"]]), 0)
        self.assertEqual(check([["one", "two"], ["one", "two"]]), 1)
        self.assertEqual(check([["two"], ["one"]]), 1)

    def test_embedded_imports_are_not_demand(self):
        self.assertNotIn("_OwnThing", rows(self.build()))

    def test_ranked_lists_sorted_by_apps(self):
        f = self.build()
        lines = f["ranked/selectors.tsv"].splitlines()
        self.assertEqual(lines[1], "1\t3\tinit")
        n02 = f["ranked/N02.tsv"].splitlines()
        self.assertEqual(n02[1].split("\t")[:2], ["1", "3"])

    def test_detail_hash_must_match_e01_pin(self):
        with tempfile.TemporaryDirectory() as t:
            e01, det = fixture(t, tamper="two")
            with self.assertRaises(demand.Fail) as cm:
                demand.load(e01, det)
            self.assertEqual(cm.exception.code, "DETAIL_HASH")

    def test_unknown_exclude_rejected(self):
        with self.assertRaises(demand.Fail) as cm:
            demand.load(self.e01, self.det, ["nope"])
        self.assertEqual(cm.exception.code, "UNKNOWN_APP")

    def test_negative_control_exact(self):
        apps = demand.load(self.e01, self.det)
        full = control.counts(demand.build(apps, demand.Owners()))
        for app in apps:
            less = control.counts(demand.build([a for a in apps if a is not app], demand.Owners()))
            self.assertEqual(control.diff(full, less, app), [])
        # and the control notices a wrong count
        less = control.counts(demand.build(apps[1:], demand.Owners()))
        self.assertTrue(control.diff(full, less, apps[1]))

    def test_check_mode_detects_drift(self):
        out = os.path.join(self.tmp.name, "out")
        os.makedirs(out)
        base = ["demand.py", "--e01", self.e01, "--detail", self.det, "--out", out]
        self.assertEqual(demand.main(base), 0)
        self.assertEqual(demand.main(base + ["--check"]), 0)
        with open(os.path.join(out, "matrix.tsv"), "a") as f:
            f.write("1\tL05\tc\t/usr/lib/libSystem.B.dylib\t_fake\tone\n")
        self.assertEqual(demand.main(base + ["--check"]), 1)


class Owners(unittest.TestCase):
    def test_braces(self):
        self.assertEqual(demand.braces("/a/{x,y}.b"), ["/a/x.b", "/a/y.b"])

    def test_unknown_library_is_unowned(self):
        self.assertEqual(demand.Owners()("/System/Library/Frameworks/Nope.framework/Versions/A/Nope", "_x"), "unowned")

    def test_rule_owners_exist_in_plan(self):
        tasks = json.load(open(os.path.join(HERE, "..", "..", "plan", "v2", "tasks.json")))
        ids = {t["id"] for t in (tasks["tasks"] if isinstance(tasks, dict) else tasks)}
        for r in json.load(open(demand.OWNERS))["rules"]:
            self.assertIn(r["owner"], ids, r)


class Committed(unittest.TestCase):
    """The committed matrix is internally consistent (no E01 data needed)."""

    def test_matrix_counts_and_ranked_lists(self):
        m = os.path.join(HERE, "matrix.tsv")
        summary = json.load(open(os.path.join(HERE, "summary.json")))
        text = open(m).read()
        self.assertEqual(hashlib.sha256(text.encode()).hexdigest(), summary["matrix_sha256"])
        per_owner = {}
        for line in text.splitlines()[1:]:
            n, o, k, lib, sym, ids = line.split("\t")
            self.assertEqual(int(n), len(set(ids.split(","))), sym)
            self.assertTrue(set(ids.split(",")) <= set(summary["app_ids"]))
            per_owner[o] = per_owner.get(o, 0) + 1
        self.assertEqual(sum(per_owner.values()), summary["symbols"])
        for o, c in per_owner.items():
            self.assertEqual(summary["owners"][o]["symbols"], c)
            self.assertEqual(len(open(os.path.join(HERE, "ranked", f"{o}.tsv")).read().splitlines()) - 1, c)


if __name__ == "__main__":
    unittest.main()
