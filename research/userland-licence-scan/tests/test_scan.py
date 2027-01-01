"""I04-1 tests: fingerprint fix, label reconciliation, negative controls.

Synthetic trees only (short licence excerpts, no upstream source). Run:
  python3 -I -m unittest discover -s tests
"""

import collections
import copy
import json
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
import scan  # noqa: E402

i01 = scan.i01
POL = i01.a11.load_policy()

# Excerpts of the full licence texts: the sentences that decide each fingerprint.
GPL3_TEXT = (
    "GNU GENERAL PUBLIC LICENSE\nVersion 3, 29 June 2007\n"
    "The gnu general public license is a free, copyleft license for software and other "
    "kinds of works.\n"
    "13. Use with the GNU Affero General Public License.\n"
    "You should also get your employer to sign a copyright disclaimer. The GNU Lesser "
    "General Public License instead of this License.\n"
    "This program is free software: you can redistribute it and/or modify it under the "
    "terms of the gnu general public license as published by the Free Software Foundation, "
    "either version 3 of the License, or (at your option) any later version.\n")
MPL2_TEXT = (
    "Mozilla Public License Version 2.0\n"
    "1.12. \"Secondary License\" means either the gnu general public license, Version 2.0, "
    "the gnu lesser general public license, Version 2.1, the GNU Affero General Public "
    "License, Version 3.0, or any later versions of those licenses.\n")
# LLVM's LICENSE.TXT: Apache-2.0 with the LLVM exception, whose last paragraph names
# GPLv2 only to keep the code compatible with it (compiler-rt lib/builtins/LLVM-LICENSE.TXT).
LLVM_TEXT = (
    "Apache License\nVersion 2.0, January 2004\nhttp://www.apache.org/licenses/\n"
    "---- LLVM Exceptions to the Apache 2.0 License ----\n"
    "In addition, if you combine or link compiled forms of this Software with software that "
    "is licensed under the GPLv2 (\"Combined Software\") and if a court of competent "
    "jurisdiction determines that the patent provision (Section 3), the indemnity provision "
    "(Section 9) or other Section of the License conflicts with the conditions of the GPLv2, "
    "you may retroactively and prospectively choose to deem waived or otherwise exclude such "
    "Section(s) of the License, but only in their entirety and only with respect to the "
    "Combined Software.\n")
GPL3_PLUS_HEADER = (
    "/*\n * This program is free software: you can redistribute it and/or modify it under\n"
    " * the terms of the gnu general public license as published by the Free Software\n"
    " * Foundation, either version 3 of the License, or (at your option) any later version.\n"
    " */\nint planted(void) { return 0; }\n")
APACHE_HEADER = "// SPDX-License-Identifier: Apache-2.0\nint f(void) { return 1; }\n"


def tree(files):
    d = tempfile.mkdtemp(prefix="i04-1-test-")
    for rel, text in files.items():
        p = os.path.join(d, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as f:
            f.write(text)
    return d


def licence_of(text, name="LICENSE", stock=False):
    d = tree({name: text})
    s = i01.scan_tree(d, [name], scan.rules(stock=stock), POL)
    return s["licenses"][name]["license"]


def scan_synthetic(files, compiled, dylib, path="src/external/synthetic"):
    """Scan a synthetic submodule fork the way scan.py scan does."""
    src = tree({path + "/" + k: v for k, v in files.items()})
    fork = {"fork": "synthetic", "path": path, "kind": "submodule", "url": "", "revision": "0" * 40,
            "dylibs": [dylib]}
    comp = {path + "/" + c for c in compiled}
    return scan.scan_fork(src, fork, comp, scan.rules(), POL)


class Fingerprints(unittest.TestCase):
    def test_stock_i01_rules_misread_gpl3_as_agpl(self):
        # The I01 defect this ticket reports: a GPL-3.0 LICENSE reads as AGPL.
        self.assertEqual(licence_of(GPL3_TEXT, stock=True), "AGPL-3.0-or-later")
        self.assertEqual(licence_of(MPL2_TEXT, stock=True), "AGPL-3.0-only")

    def test_corrected_rules(self):
        self.assertEqual(licence_of(GPL3_TEXT), "GPL-3.0-only")
        self.assertEqual(licence_of(MPL2_TEXT), "MPL-2.0")

    def test_gpl3_header_grant_still_or_later(self):
        d = tree({"a.c": GPL3_PLUS_HEADER})
        s = i01.scan_tree(d, ["a.c"], scan.rules(), POL)
        self.assertEqual(s["licenses"]["a.c"]["license"], "GPL-3.0-or-later")

    def test_compiler_rt_llvm_licence_is_not_gpl(self):
        # The claimed compiler-rt GPL-3.0 hit: LLVM-LICENSE.TXT mentions GPLv2 in the
        # LLVM exception. Under both rule sets it scans as Apache, never GPL.
        for stock in (True, False):
            got = licence_of(LLVM_TEXT, name="LLVM-LICENSE.TXT", stock=stock)
            self.assertNotIn("GPL", got, (stock, got))


class Reconcile(unittest.TestCase):
    LIB = "/usr/lib/system/libsynthetic.dylib"

    def labels(self, rep):
        return scan.build_labels({"synthetic": rep})

    def test_label_is_and_of_compiled_files(self):
        rep = scan_synthetic({"LICENSE": MPL2_TEXT, "a.c": APACHE_HEADER, "b.c": "int b;\n",
                              "unused.c": GPL3_PLUS_HEADER}, ["a.c", "b.c"], self.LIB)
        w = self.labels(rep)["map"][self.LIB]
        self.assertEqual(w["licence"], "Apache-2.0 AND MPL-2.0")
        self.assertEqual(w["gpl_compiled"], [])  # unused.c is in the tree, not compiled
        self.assertEqual(rep["tree_counts"]["GPL-3.0-or-later"], 1)

    def test_planted_gpl_file_in_apache_fork_fails_by_name(self):
        files = {"LICENSE": "Apache License\nVersion 2.0, January 2004\n", "a.c": APACHE_HEADER}
        clean = scan_synthetic(files, ["a.c"], self.LIB)
        lmap = {self.LIB: {"licence": "Apache-2.0"}}
        self.assertEqual(scan.check_map(lmap, {"synthetic": clean}), [])
        planted = scan_synthetic(dict(files, **{"planted.c": GPL3_PLUS_HEADER}),
                                 ["a.c", "planted.c"], self.LIB)
        errs = scan.check_map(lmap, {"synthetic": planted})
        self.assertEqual(len(errs), 1)
        self.assertIn("LABEL_MISMATCH libsynthetic.dylib (synthetic)", errs[0])
        self.assertIn("omits GPL-3.0-or-later (1 files)", errs[0])
        self.assertIn("src/external/synthetic/planted.c",
                      self.labels(planted)["map"][self.LIB]["gpl_compiled"])

    def test_missing_label_fails_by_name(self):
        rep = scan_synthetic({"a.c": APACHE_HEADER}, ["a.c"], self.LIB)
        errs = scan.check_map({}, {"synthetic": rep})
        self.assertEqual(errs, ["LABEL_MISSING libsynthetic.dylib (synthetic): no label; "
                                "scan says Apache-2.0"])


class CommittedReports(unittest.TestCase):
    CF = "/System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation"
    DISPATCH = "/usr/lib/system/libdispatch.dylib"

    @classmethod
    def setUpClass(cls):
        cls.reps = scan.reports()
        cls.labels = scan.load(os.path.join(scan.HERE, "labels.json"))

    def test_every_fork_has_a_report(self):
        self.assertEqual(sorted(self.reps), sorted(f["fork"] for f in scan.forks()["forks"]))
        for name, rep in self.reps.items():
            self.assertTrue(rep["files"], name)
            self.assertTrue(set(rep["compiled"]) <= set(rep["files"]), name)

    def test_pins_and_compiled_coverage(self):
        manifest = scan.forks()
        seen = set()
        for fork in manifest["forks"]:
            report = self.reps[fork["fork"]]
            for field in ("fork", "path", "kind", "url", "revision", "dylibs"):
                self.assertEqual(report[field], fork[field])
            raw = collections.Counter(report["stock_differences"].get(p, v)[0]
                                           for p, v in report["files"].items())
            self.assertEqual(raw, report["stock_counts"])
            if fork["kind"] != "tirol":
                seen.update(fork["path"] + "/" + p for p in report["compiled"])
        skip = tuple(f["path"] + "/" for f in manifest["not_forks"])
        self.assertEqual(seen, {p for p in scan.compiled_paths() if not p.startswith(skip)})

    def test_separate_cmake_targets(self):
        for name, target, count in [("libc", "libsystem_darwin.dylib", 12),
                                    ("libsystem", "libsystem_containermanager.dylib", 4)]:
            r = self.reps[name]
            by_lib = {os.path.basename(lib): scan.library_files(r, lib) for lib in r["dylibs"]}
            self.assertEqual(len(by_lib[target]), count)
            self.assertCountEqual(sum(by_lib.values(), []), r["compiled"])

    def test_committed_labels_match_reports(self):
        self.assertEqual(scan.build_labels(self.reps), self.labels)
        self.assertEqual(scan.check_map(self.labels["map"], self.reps), [])

    def test_cf_relabelled_agpl_fails_by_name(self):
        lmap = copy.deepcopy(self.labels["map"])
        lmap[self.CF]["licence"] = "AGPL-3.0-only"
        errs = scan.check_map(lmap, self.reps)
        self.assertEqual(len(errs), 1)
        self.assertTrue(errs[0].startswith(
            "LABEL_MISMATCH CoreFoundation (corefoundation + swift-corelibs-foundation)"), errs[0])
        self.assertIn("names AGPL-3.0-only, found on no compiled file", errs[0])

    def test_planted_gpl_in_libdispatch_fails_by_name(self):
        reps = copy.deepcopy(self.reps)
        rep = reps["libdispatch"]
        self.assertEqual(self.labels["map"][self.DISPATCH]["licence"], "Apache-2.0")
        rep["files"]["src/planted.c"] = ["GPL-3.0-or-later", "header: GPL-3.0-or-later"]
        rep["compiled"].append("src/planted.c")
        errs = scan.check_map(self.labels["map"], reps)
        self.assertEqual(len(errs), 1)
        self.assertIn("LABEL_MISMATCH libdispatch.dylib (libdispatch)", errs[0])
        self.assertIn("omits GPL-3.0-or-later (1 files)", errs[0])

    def test_compiler_rt_resolution(self):
        rep = self.reps["compiler-rt"]
        self.assertFalse([f for f, (lic, _) in rep["files"].items() if "GPL" in lic])
        self.assertEqual(rep["files"]["lib/builtins/LLVM-LICENSE.TXT"][0], "Apache-2.0")

    def test_no_agpl_on_any_compiled_file(self):
        for name, rep in self.reps.items():
            for f in rep["compiled"]:
                self.assertNotIn("AGPL", rep["files"][f][0], (name, f))


if __name__ == "__main__":
    unittest.main()
