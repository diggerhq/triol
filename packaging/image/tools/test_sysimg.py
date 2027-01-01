#!/usr/bin/env python3
"""Host unit tests for tools/sysimg.py and the `tirol` serial judge (no cargo, no QEMU)."""
import copy
import importlib.machinery
import importlib.util
import json
import os
import shutil
import stat
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
IMG = os.path.dirname(HERE)
sys.path.insert(0, HERE)
import sysimg  # noqa: E402
from sysimg import Bad  # noqa: E402

_loader = importlib.machinery.SourceFileLoader("tirol_cli", os.path.join(IMG, "tirol"))
_spec = importlib.util.spec_from_loader("tirol_cli", _loader)
tirol = importlib.util.module_from_spec(_spec)
_loader.exec_module(tirol)

INPUTS = os.path.join(IMG, "tests", "inputs.stub.json")
HELLO = os.path.join(IMG, "tests", "Hello.app")
APPKIT = "System/Library/Frameworks/AppKit.framework/Versions/A/AppKit"


def build(inputs=INPUTS):
    with tempfile.TemporaryDirectory() as t:
        sysimg.layout(inputs, t)
        return sysimg.build_manifest("system", "0.1.0", sysimg.walk(t))


class Tmp(unittest.TestCase):
    def setUp(self):
        self.t = tempfile.mkdtemp()

    def tearDown(self):
        shutil.rmtree(self.t)

    def inputs_copy(self, edit):
        """Copy tests/ to a temp dir, apply edit(spec) and return the new inputs path."""
        d = os.path.join(self.t, "tests")
        shutil.copytree(os.path.join(IMG, "tests"), d, symlinks=True)
        p = os.path.join(d, "inputs.stub.json")
        with open(p) as f:
            spec = json.load(f)
        edit(spec, d)
        with open(p, "w") as f:
            json.dump(spec, f)
        return p


class Manifest(Tmp):
    def test_stub_image_has_every_class_and_notices(self):
        m, tree = build()
        p = sysimg.parse_manifest(m)
        paths = [f[0] for f in p["files"]]
        self.assertIn(b"usr/share/tirol/NOTICE", paths)
        self.assertIn(b"usr/share/tirol/provenance/z01-stub-inputs.json", paths)
        self.assertIn(b"bin/sh", paths)
        sysimg.check_tree(p, tree)

    def test_deterministic_across_order_mtime_and_umask(self):
        a = build()
        def scramble(spec, d):
            spec["files"].reverse()
            for dp, _, fs in os.walk(d):
                for f in fs:
                    os.chmod(os.path.join(dp, f), 0o600)
                    os.utime(os.path.join(dp, f), (1, 123456789))
        old = os.umask(0o077)
        try:
            b = build(self.inputs_copy(scramble))
        finally:
            os.umask(old)
        self.assertEqual(a, b)

    def test_modes_normalised(self):
        m, _ = build()
        self.assertIn(b" 755 bin/sh\n", m)
        self.assertIn(b" 644 usr/lib/libSystem.B.dylib\n", m)

    def test_unsorted_and_bad_end_rejected(self):
        m, _ = build()
        lines = m.split(b"\n")
        i = next(k for k, l in enumerate(lines) if l.startswith(b"file"))
        lines[i], lines[i + 1] = lines[i + 1], lines[i]
        with self.assertRaises(Bad):
            sysimg.parse_manifest(b"\n".join(lines))
        with self.assertRaises(Bad):
            sysimg.parse_manifest(m.replace(b"\nend ", b"\nend 9"))

    def test_tampered_tree_named(self):
        m, tree = build()
        img = sysimg.image(b"\x7fELF", m, tree)
        bad = sysimg.tamper(img, APPKIT, lambda d: d[:-1] + b"X")
        with self.assertRaisesRegex(Bad, "AppKit"):
            sysimg.verify_image(bad)
        good = sysimg.tamper(img, APPKIT, lambda d: d[:-1] + b"X", update_manifest=True)
        sysimg.verify_image(good)  # consistent: only the root anchor catches it
        with self.assertRaisesRegex(Bad, "manifest root"):
            sysimg.verify_image(good, root=sysimg.sha256(m))


class Inputs(Tmp):
    def expect(self, edit, msg):
        with self.assertRaisesRegex(Bad, msg):
            build(self.inputs_copy(edit))

    def test_pin_mismatch(self):
        def e(spec, d):
            with open(os.path.join(d, "stubs", "bin", "sh"), "ab") as f:
                f.write(b"x")
        self.expect(e, "pin mismatch")

    def test_missing_provenance(self):
        def e(spec, d):
            next(f for f in spec["files"] if f["path"] == "bin/sh").pop("provenance")
        self.expect(e, "no provenance")

    def test_incomplete_provenance(self):
        def e(spec, d):
            p = os.path.join(d, "stubs", "stub-provenance.json")
            with open(p) as f:
                j = json.load(f)
            del j["license"]
            with open(p, "w") as f:
                json.dump(j, f)
        self.expect(e, "missing license")

    def test_role_path_mismatch(self):
        def e(spec, d):
            next(f for f in spec["files"] if f["path"] == "bin/sh")["role"] = "framework"
        self.expect(e, "does not match")

    def test_missing_role(self):
        def e(spec, d):
            spec["files"] = [f for f in spec["files"] if f.get("role") != "shell"]
        self.expect(e, "lacks")

    def test_link_escape(self):
        def e(spec, d):
            spec["files"].append({"path": "usr/lib/evil", "link": "../../../etc/passwd"})
        self.expect(e, "escapes")

    def test_absolute_link(self):
        def e(spec, d):
            spec["files"].append({"path": "usr/lib/evil", "link": "/etc/passwd"})
        self.expect(e, "bad link target")

    def test_generated_path_reserved(self):
        def e(spec, d):
            spec["files"].append({"path": "usr/share/tirol/NOTICE", "link": "x"})
        self.expect(e, "generated")

    def test_bad_path(self):
        def e(spec, d):
            next(f for f in spec["files"] if f["path"] == "bin/sh")["path"] = "bin/s h"
        self.expect(e, "bad path")


class Walk(Tmp):
    def test_fifo_rejected(self):
        os.mkfifo(os.path.join(self.t, "p"))
        with self.assertRaisesRegex(Bad, "unsupported file type"):
            sysimg.walk(self.t)


class Bundle(Tmp):
    def test_stage_hello(self):
        vol, bsha, ex = tirol.stage_bundle(HELLO)
        self.assertEqual(ex, "Contents/MacOS/Hello")
        e = sysimg.twv.read_volume(vol)
        self.assertEqual(sysimg.sha256(e[b"manifest"]), bsha)
        self.assertEqual(sysimg.parse_manifest(e[b"manifest"])["exec"], b"Contents/MacOS/Hello")

    def test_missing_exec(self):
        d = os.path.join(self.t, "X.app")
        shutil.copytree(HELLO, d)
        os.remove(os.path.join(d, "Contents", "MacOS", "Hello"))
        with self.assertRaisesRegex(Bad, "exec not in bundle"):
            tirol.stage_bundle(d)

    def test_not_a_bundle(self):
        with self.assertRaises(Bad):
            tirol.stage_bundle(self.t)


GOOD = [
    "firmware noise",
    "Z0 BOOT 0.1.0 " + "a" * 64,
    "Z0 SYSTEM ok files=1 links=0 bytes=1 usr-lib=1 framework=1 service=1 shell=1",
    "Z0 BUNDLE ok " + "b" * 64 + " exec=Contents/MacOS/Hello bytes=3",
    "T0 UNSUPPORTED 1 app_launch",
    "Z0 OFF",
]


class Judge(unittest.TestCase):
    def j(self, lines):
        return tirol.judge(lines, "b" * 64, "Contents/MacOS/Hello")

    def test_good(self):
        self.assertEqual(self.j(GOOD), ("unsupported", "app_launch"))

    def test_negatives(self):
        cases = {
            "missing OFF": GOOD[:-1],
            "extra line": GOOD + ["junk"],
            "fail record": GOOD[:2] + ["Z0 FAIL system file x", "Z0 OFF"],
            "wrong bundle": [l.replace("b" * 64, "c" * 64) for l in GOOD],
            "zero class": [l.replace("shell=1", "shell=0") for l in GOOD],
            "no boot": GOOD[2:],
            "bad unsupported": [l.replace("app_launch", "App") for l in GOOD],
        }
        for name, lines in cases.items():
            self.assertEqual(self.j(lines)[0], "fail", name)


if __name__ == "__main__":
    unittest.main(verbosity=1)
