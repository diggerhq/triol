"""U10-4-2 tests: extractors on synthetic bytes, the planted fixture app
(positive and negative control), and table shape.

Every input is built here from scratch; no third-party bytes are needed.
"""
import os
import struct
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(ROOT, "tools"))

import demand  # noqa: E402  (puts E01 tools on the path)
import calls  # noqa: E402
import fixture  # noqa: E402
import macho  # noqa: E402
import nib  # noqa: E402

DEMAND = os.path.join(ROOT, "tools", "demand.py")


def run_fixture(*disable):
    args = [sys.executable, "-I", DEMAND, "fixture"]
    for d in disable:
        args += ["--disable", d]
    return subprocess.run(args, capture_output=True, text=True)


class Nib(unittest.TestCase):
    def test_system_resource(self):
        self.assertEqual(nib.names(fixture.symbol_nib("gearshape")), ["gearshape"])

    def test_non_system_catalog_ignored(self):
        b = fixture.nibarchive([
            ("NSCustomResource", [("NSCatalogName", ("obj", 1)), ("NSResourceName", ("obj", 2))]),
            ("NSString", [("NS.bytes", b"NSImage")]),
            ("NSString", [("NS.bytes", b"AppIcon")]),
        ])
        self.assertEqual(nib.names(b), [])

    def test_truncated_archive_rejected(self):
        b = fixture.symbol_nib("gearshape")
        with self.assertRaises(nib.NibError):
            nib.names(b[:60])

    def test_kind_by_path(self):
        self.assertEqual(nib.kind("A.app/Contents/Resources/Base.lproj/Main.storyboardc/X.nib"), "storyboard")
        self.assertEqual(nib.kind("A.app/Contents/Resources/Base.lproj/Prefs.nib"), "nib")
        self.assertFalse(nib.is_nib_path("A.app/Contents/Resources/nibble.txt"))


class Calls(unittest.TestCase):
    def scan(self, data):
        return calls.scan_image(calls.Image(data, macho))

    def test_small_string(self):
        self.assertEqual(self.scan(fixture.swift_macho("trash")), [("swiftui-call", "trash")])

    def test_other_import_not_watched(self):
        self.assertEqual(self.scan(fixture.swift_macho("trash", imported="_$s7SwiftUI4TextVyACSScfC")), [])

    def test_small_string_decoder(self):
        w0, w1 = fixture.swift_small("xmark.circle.fill"[:15])
        self.assertEqual(calls.swift_string(None, w0, w1), b"xmark.circle.fi")

    def test_non_literal_is_none(self):
        self.assertIsNone(calls.swift_string(None, ("arg", 0), 0))
        self.assertIsNone(calls.swift_string(None, 1, 2))


class Fixture(unittest.TestCase):
    """The negative control from the brief."""

    def test_both_names_found(self):
        r = run_fixture()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn(f"ok {fixture.STORYBOARD_NAME} (storyboard)", r.stdout)
        self.assertIn(f"ok {fixture.SWIFT_NAME} (swiftui-call)", r.stdout)

    def test_nib_extractor_disabled_fails_by_name(self):
        r = run_fixture("nib")
        self.assertEqual(r.returncode, 1)
        self.assertIn(f"MISSING {fixture.STORYBOARD_NAME} (storyboard)", r.stdout)
        self.assertNotIn(f"MISSING {fixture.SWIFT_NAME}", r.stdout)

    def test_call_extractor_disabled_fails_by_name(self):
        r = run_fixture("calls")
        self.assertEqual(r.returncode, 1)
        self.assertIn(f"MISSING {fixture.SWIFT_NAME} (swiftui-call)", r.stdout)
        self.assertNotIn(f"MISSING {fixture.STORYBOARD_NAME}", r.stdout)

    def test_tables_cite_app_and_kind(self):
        with tempfile.TemporaryDirectory() as tmp:
            fixture.plant(tmp)
            t = demand.tables({"fixture": demand.scan_tree(tmp)})
        rows = t["names.tsv"].splitlines()
        self.assertEqual(rows[0], "name\tapps\tsources\tapp_sources")
        self.assertIn("fixture.storyboard\t1\tstoryboard\tfixture:storyboard", rows)
        self.assertIn("fixture.swift\t1\tswiftui-call\tfixture:swiftui-call", rows)


class Committed(unittest.TestCase):
    """The published tables are well formed and every row cites app:kind."""

    def test_names_rows(self):
        with open(os.path.join(ROOT, "names.tsv")) as f:
            rows = [l.rstrip("\n").split("\t") for l in f]
        self.assertEqual(rows[0], ["name", "apps", "sources", "app_sources"])
        last = None
        for name, apps, sources, cite in rows[1:]:
            parts = cite.split(";")
            self.assertEqual(int(apps), len(parts), name)
            kinds = set()
            for p in parts:
                app, ks = p.split(":")
                self.assertTrue(app, name)
                for k in ks.split("+"):
                    self.assertIn(k, demand.KINDS, name)
                    kinds.add(k)
            self.assertEqual(set(sources.split(",")), kinds, name)
            key = (-int(apps), name)
            if last:
                self.assertLess(last, key)
            last = key


if __name__ == "__main__":
    unittest.main()
