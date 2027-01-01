"""I04 tests: the rule on synthetic inputs, and negative controls on the committed record.

Original code (Apache-2.0). Run: python3 -I -m unittest discover -s tests (from research/userland-choice).
"""
import copy, json, os, sys, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
import decide  # noqa: E402
import verify  # noqa: E402

SYS = "/usr/lib/libSystem.B.dylib"
C = "/usr/lib/system/libsystem_c.dylib"
K = "/usr/lib/system/libsystem_kernel.dylib"
O = "/usr/lib/libobjc.A.dylib"


def i02row(lib, image, lic="AGPL-3.0-or-later", arm64="builds"):
    return {"install_name": lib, "image": image, "arm64": arm64, "license": lic,
            "license_class": "strong", "loads_on_tirol": "blocked"}


def mrow(image, demanded, source="src/external/x"):
    return {"image": image, "exports": len(demanded) + 10, "exports_demanded": sorted(demanded),
            "units": 3, "source": source, "source_commit": "a" * 40, "source_commit_date": "2024-01-01",
            "source_licences": {"MPL-2.0": 2, "APSL-2.0": 1}}


def i03row(name, link="not attempted"):
    return {"name": name, "tag": name + "-1", "commit": "b" * 40, "units": 10, "compiled": 1, "failed": 9,
            "link": {"status": link}, "first_cause": {"xnu only (excluded)": 9}, "scan_excluded": {},
            "loads_on_tirol": "blocked"}


def synthetic():
    return {
        "scope": {"libraries": [
            {"lib": SYS, "apple": "Libsystem", "tirol": "runtime/libsystem", "tickets": ["C04"]},
            {"lib": C, "apple": "Libc", "tirol": None, "tickets": ["L05"]},
            {"lib": K, "apple": None, "tirol": "runtime/libsystem_kernel", "tickets": ["L04"], "host_bridge": True},
            {"lib": O, "apple": "objc4", "tirol": None, "tickets": ["R01"]},
        ]},
        "darling": {"darling_rev": "d" * 40, "rows": {
            SYS: mrow("sys/libSystem.B.dylib", []),
            C: mrow("c/libsystem_c.dylib", ["_printf", "_strlen"]),
            K: mrow("k/libsystem_kernel.dylib", ["_write", "___error"]),
            O: mrow("o/libobjc.A.dylib", ["_objc_msgSend"]),
        }},
        "tirol": {"rows": {SYS: {"exports": 2, "exports_demanded": ["_write", "___error"]},
                           K: {"exports": 5, "exports_demanded": ["_write"]}}},
        "i02": {"rows": [i02row(SYS, "sys/libSystem.B.dylib"), i02row(C, "c/libsystem_c.dylib"),
                         i02row(K, "k/libsystem_kernel.dylib"), i02row(O, "o/libobjc.A.dylib")]},
        "i03": {"rows": [i03row("Libsystem"), i03row("Libc"), i03row("objc4")]},
        "demand": {SYS: {"_printf": {"a", "b"}, "_strlen": {"a"}, "_write": {"a", "b", "c"},
                         "___error": {"c"}, "_qsort": {"b"}},
                   O: {"_objc_msgSend": {"a", "b"}, "_objc_retain": {"a"}}},
        "c01": ["_write", "_printf"],
        "darling_files": {},
        "sources": {},
    }


def rows(d):
    return {r["lib"]: r for r in decide.decide(d)[0]["rows"]}


class Rule(unittest.TestCase):
    def test_positive_choices(self):
        r = rows(synthetic())
        self.assertEqual(r[C]["choice"], "darling")           # builds, Apple does not link
        self.assertEqual(r[C]["demand"], {"symbols": 2, "apps": 2, "bind_cells": 3})
        self.assertEqual(r[K]["choice"], "tirol")             # Darling's is the host bridge
        self.assertEqual(r[K]["gap"], 1)                      # ___error not in Tirol's
        self.assertEqual(r[O]["choice"], "darling")
        self.assertEqual(r[O]["gap"], 1)                      # _objc_retain not exported
        self.assertEqual(r[SYS]["choice"], "darling")         # umbrella re-exports 4 of 5
        self.assertEqual(r[SYS]["unattributed"], ["_qsort"])
        self.assertEqual(r[SYS]["c01_binds"], 2)

    def test_apple_wins_tie_when_linked(self):
        d = synthetic()
        d["i03"]["rows"][1] = i03row("Libc", link="linked")
        # A linked Apple release with no measured exports provides 0: Darling still wins on numbers.
        self.assertEqual(rows(d)[C]["choice"], "darling")
        d["darling"]["rows"][C]["exports_demanded"] = []
        self.assertEqual(rows(d)[C]["choice"], "apple")

    def test_not_built_falls_back_to_original(self):
        d = synthetic()
        d["i02"]["rows"][3]["arm64"] = "fails"
        self.assertEqual(rows(d)[O]["choice"], "original")
        self.assertEqual(rows(d)[O]["gap"], 2)

    def test_negative_changed_number_is_rejected(self):
        d = synthetic()
        files = decide.render(d)
        self.assertEqual(decide.check(d, files), [])
        e = copy.deepcopy(d)
        e["darling"]["rows"][C]["exports_demanded"] = ["_printf"]  # a number I02 did not produce
        self.assertTrue(decide.check(e, files))

    def test_negative_forged_choice_is_rejected(self):
        d = synthetic()
        files = decide.render(d)
        dec = json.loads(files["decision.json"])
        for r in dec["rows"]:
            if r["lib"] == K:
                r["choice"] = "darling"
        files["decision.json"] = json.dumps(dec, indent=1, sort_keys=True) + "\n"
        self.assertTrue(decide.check(d, files))


class Verify(unittest.TestCase):
    def test_darling_remeasure_mismatch_rejected(self):
        have = {"darling_rev": "x", "rows": {C: mrow("c", ["_a"])}}
        got = copy.deepcopy(have)
        self.assertEqual(verify.diff_darling(have, got), [])
        got["rows"][C]["exports_demanded"] = ["_a", "_b"]
        self.assertEqual(len(verify.diff_darling(have, got)), 1)

    def test_i03_rebuild_mismatch_rejected(self):
        have = {"rows": [dict(i03row("Libc"), objects_sha256="1")]}
        got = {"rows": [dict(i03row("Libc"), objects_sha256="2")]}
        self.assertEqual(verify.diff_i03(have, got), [])  # digest is not compared (CFVersion.c __DATE__)
        got["rows"][0]["compiled"] = 2
        self.assertEqual(len(verify.diff_i03(have, got)), 1)


@unittest.skipUnless(os.path.exists(os.path.join(os.path.dirname(HERE), "decision.json")), "no committed record")
class Committed(unittest.TestCase):
    def test_committed_record_reproduces(self):
        self.assertEqual(decide.check(), [])

    def test_negative_committed_number_tampered(self):
        files = decide.committed()
        dec = json.loads(files["decision.json"])
        dec["rows"][1]["darling"]["provides"] += 1
        files["decision.json"] = json.dumps(dec, indent=1, sort_keys=True) + "\n"
        self.assertEqual(decide.check(files=files), ["REJECT decision.json: does not reproduce from the inputs"])

    def test_every_required_library_decided(self):
        dec = json.loads(decide.committed()["decision.json"])
        libs = {r["lib"] for r in dec["rows"]}
        for need in (SYS, O, "/System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation",
                     "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation"):
            self.assertIn(need, libs)
        i02 = decide.load("research/darling-userland/table.json")
        umbrella = [r for r in i02["rows"] if r["image"] == "src/external/libsystem/libSystem.B.dylib"][0]
        self.assertTrue(set(umbrella["reexports"]) <= libs)
        for r in dec["rows"]:
            self.assertIn(r["choice"], ("darling", "apple", "tirol", "original"))
            self.assertTrue(r["licence"])


class CFLicence(unittest.TestCase):
    def test_committed_cf_label_passes(self):
        d = decide.inputs()
        self.assertEqual(decide.check_cf_licence(d["darling_files"], decide.committed()), [])

    def test_negative_cf_old_label(self):
        files = decide.committed()
        m = json.loads(files["license-map.json"])
        m["map"][decide.CF]["licence"] = "AGPL-3.0-only"
        files["license-map.json"] = json.dumps(m, indent=1, sort_keys=True) + "\n"
        bad = decide.check(files=files)
        self.assertTrue(any(b.startswith("REJECT CF licence: label 'AGPL-3.0-only' expected") and "GPL-3.0-or-later" in b for b in bad), bad)

    def test_negative_listed_gpl_file_relabelled(self):
        d = decide.inputs()
        f = copy.deepcopy(d["darling_files"])
        p = decide.CF_PREFIX + "CFPasteboard.c"
        self.assertIn("GPL-3.0-or-later", f[p]["licence"])
        f[p]["licence"] = "APSL-2.0"
        bad = decide.check_cf_licence(f, decide.committed())
        self.assertIn("REJECT CF GPL files: %s is listed but labelled APSL-2.0" % p, bad)


class Licence(unittest.TestCase):
    def setUp(self):
        import tempfile
        self.t = tempfile.TemporaryDirectory()
        self.addCleanup(self.t.cleanup)

    def put(self, name, text):
        p = os.path.join(self.t.name, name)
        with open(p, "w") as f:
            f.write(text)
        return p

    def test_mpl_default_is_not_agpl(self):
        import measure
        p = self.put("LICENSE", "For files in this repository that include license text, the license specifies that files' license.\n\n"
                     "All other files are licensed under the [Mozilla Public License](https://www.mozilla.org/MPL/2.0/).\n\n"
                     "Mozilla Public License Version 2.0\n... Lesser General Public License, Version 2.1, the GNU Affero General Public License ...\n")
        self.assertEqual(measure.classify_licence_file(p), "MPL-2.0")

    def test_headers(self):
        import measure
        self.assertEqual(measure.classify(self.put("a.c", "/* @APPLE_LICENSE_" + "HEADER_START@ subject to the " + measure.APSL_NAME + " Version 2.0 */")), "APSL-2.0")
        self.assertEqual(measure.classify(self.put("b.c", "// SPDX-License-" + "Identifier: GPL-3.0-or-later\n")), "GPL-3.0-or-later")
        self.assertEqual(measure.classify(self.put("c.c", "// Copyright (c) 2014 Apportable.\n")), "NONE")

    def test_class(self):
        self.assertEqual(decide.per_file_licence({"MPL-2.0": 5, "APSL-2.0": 9}), ("APSL-2.0 AND MPL-2.0", "weak"))
        self.assertEqual(decide.per_file_licence({"GPL-3.0-or-later": 1, "MIT": 4})[1], "strong")


if __name__ == "__main__":
    unittest.main()
