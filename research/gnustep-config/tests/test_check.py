#!/usr/bin/env python3
"""Positive and negative cases for tools/check.py. Fixtures are written here
(a few #define lines), not copied from GNUstep."""
import json, os, shutil, sys, tempfile, unittest
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "tools"))
import check

GOOD = {"GS_SIZEOF_SHORT": "2", "GS_SIZEOF_INT": "4", "GS_SIZEOF_LONG": "8", "GS_SIZEOF_LONG_LONG": "8",
        "GS_SIZEOF_FLOAT": "4", "GS_SIZEOF_DOUBLE": "8", "GS_SIZEOF_VOIDP": "8", "GS_WORDS_BIGENDIAN": "0"}


def header(d):
    return "".join("#define\t%s\t\t%s\n" % kv for kv in d.items())


class StaticAsserts(unittest.TestCase):
    def test_good_header_passes(self):
        self.assertEqual(check.static_asserts(check.gsconfig_defines(header(GOOD))), [])

    def assertRejected(self, **change):
        errs = check.static_asserts(check.gsconfig_defines(header(dict(GOOD, **change))))
        self.assertTrue(any("A02" in e for e in errs), errs)

    def test_long_4_rejected(self):
        self.assertRejected(GS_SIZEOF_LONG="4")

    def test_voidp_4_rejected(self):
        self.assertRejected(GS_SIZEOF_VOIDP="4")

    def test_big_endian_rejected(self):
        self.assertRejected(GS_WORDS_BIGENDIAN="1")

    def test_missing_define_rejected(self):
        d = dict(GOOD)
        del d["GS_SIZEOF_VOIDP"]
        self.assertEqual(check.static_asserts(d), ["missing #define GS_SIZEOF_VOIDP"])


class Results(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.got = os.path.join(self.tmp, "got")
        shutil.copytree(os.path.join(check.HERE, "results"), self.got)

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def edit(self, name, f):
        p = os.path.join(self.got, name)
        s = check.read(p)
        t = f(s)
        self.assertNotEqual(s, t)
        with open(p, "w") as f:
            f.write(t)

    def test_committed_results_pass(self):
        self.assertEqual(check.check_results(self.got), [])
        self.assertEqual(check.compare(os.path.join(check.HERE, "results"), self.got), [])

    def test_hand_edited_count_rejected(self):
        self.edit("summary.json", lambda s: s.replace('"ok": 214', '"ok": 280'))
        self.assertTrue(any("counts" in e for e in check.check_results(self.got)))

    def test_consistent_hand_edit_not_reproduced(self):
        # Flip a failing row to ok and bump the count to match: internally consistent,
        # so only the comparison with the script's own output catches it.
        rows = check.read(os.path.join(self.got, "build-files.tsv")).splitlines(True)
        i = next(i for i, r in enumerate(rows) if "libs-base/Source/NSObject.m\t" in r)
        c = rows[i].split("\t")
        rows[i] = "\t".join(c[:2] + ["ok", "1", ""]) + "\n"
        with open(os.path.join(self.got, "build-files.tsv"), "w") as f:
            f.writelines(rows)
        s = json.loads(check.read(os.path.join(self.got, "summary.json")))
        s["counts"]["gnustep-base"]["ok"] += 1
        s["required"]["libs-base/Source/NSObject.m"] = "ok"
        with open(os.path.join(self.got, "summary.json"), "w") as f:
            json.dump(s, f, indent=1, sort_keys=True)
            f.write("\n")
        self.assertEqual(check.check_results(self.got), [])
        errs = check.compare(os.path.join(check.HERE, "results"), self.got)
        self.assertTrue(any("build-files.tsv not reproduced" in e for e in errs), errs)
        self.assertTrue(any("summary.json not reproduced" in e for e in errs), errs)

    def test_answer_table_voidp_4_rejected(self):
        self.edit("answers.tsv", lambda s: s.replace("gsconfig\tac_cv_sizeof_voidp\t8", "gsconfig\tac_cv_sizeof_voidp\t4"))
        self.assertTrue(any("GS_SIZEOF_VOIDP == 8" in e for e in check.check_results(self.got)))


class Answers(unittest.TestCase):
    def test_committed_table_passes(self):
        self.assertEqual(check.check_answers(json.loads(check.read(os.path.join(check.HERE, "answers.json")))), [])

    def test_uncited_answer_rejected(self):
        self.assertEqual(check.check_answers({"base": {"HAVE_X": {"set": 1}}}), ["base.HAVE_X: table answer without src"])

    def test_probe_without_expect_rejected(self):
        self.assertEqual(check.check_answers({"base": {"HAVE_X": {"header": "x.h"}}}), ["base.HAVE_X: probe without recorded expect"])


if __name__ == "__main__":
    unittest.main()
