#!/usr/bin/env python3
"""L05 offline tests: abi.py on synthetic Mach-O images, lock.py, overlay."""
import json
import os
import re
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
import warnings

warnings.simplefilter("ignore", ResourceWarning)

HERE = os.path.dirname(os.path.abspath(__file__))
LIBC = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(LIBC, "tools"))
import abi  # noqa: E402

SF = 0x8000


def macho(ptrs, cpu=abi.CPU_TYPE_ARM64, ftype=abi.MH_DYLIB):
    """One __DATA segment at vm 0x8000 / file 0x1000 holding 3 pointers at 0x9000."""
    seg = struct.pack("<2I16s4Q4I", abi.LC_SEGMENT_64, 72, b"__DATA", 0x8000, 0x2000,
                      0x1000, 0x2000, 3, 3, 0, 0)
    hdr = struct.pack("<8I", abi.MH_MAGIC_64, cpu, 0, ftype, 1, len(seg), 0, 0)
    data = bytearray(0x3000)
    data[:len(hdr) + len(seg)] = hdr + seg
    for i, p in enumerate(ptrs):
        struct.pack_into("<Q", data, 0x1000 + 0x1000 + 8 * i, p)
    return bytes(data)


def nm(extra=(), drop=()):
    names = {"___sF": SF, "___stdinp": 0x9000, "___stdoutp": 0x9008, "___stderrp": 0x9010,
             "_fopen$DARWIN_EXTSN": 0x100}
    for n in abi.XLOCALE + abi.PRINTF_DOMAIN:
        names[n] = 0x200
    for n in extra:
        names[n] = 0x300
    return "".join("%016x T %s\n" % (a, n) for n, a in names.items() if n not in drop)


def run(image, nmtext):
    with tempfile.TemporaryDirectory() as d:
        a, b = os.path.join(d, "lib.dylib"), os.path.join(d, "nm.txt")
        open(a, "wb").write(image)
        open(b, "w").write(nmtext)
        out = subprocess.run([sys.executable, "-I", os.path.join(LIBC, "tools", "abi.py"), a, b, "--json"],
                             capture_output=True, text=True)
        return out.returncode, {c["check"]: c["result"] for c in json.loads(out.stdout)["checks"]}


GOOD = [SF, SF + 152, SF + 304]


class Abi(unittest.TestCase):
    def test_positive(self):
        rc, r = run(macho(GOOD), nm())
        self.assertEqual(rc, 0, r)
        self.assertTrue(all(v == "pass" for v in r.values()))

    def test_chained_fixup_target(self):  # high bits set, target in the low 36
        rc, r = run(macho([p | (1 << 51) | (2 << 62) for p in GOOD]), nm())
        self.assertEqual(rc, 0, r)

    def test_file_stride_wrong(self):  # a FILE of 144 bytes (e.g. a field dropped)
        rc, r = run(macho([SF, SF + 144, SF + 288]), nm())
        self.assertEqual(rc, 1)
        self.assertEqual(r["stdio.___stdinp"], "pass")
        self.assertEqual(r["stdio.___stdoutp"], "fail")
        self.assertEqual(r["stdio.___stderrp"], "fail")

    def test_swapped_std_pointers(self):
        rc, r = run(macho([SF + 152, SF, SF + 304]), nm())
        self.assertEqual((rc, r["stdio.___stdinp"], r["stdio.___stdoutp"]), (1, "fail", "fail"))

    def test_inode64_export(self):
        rc, r = run(macho(GOOD), nm(extra=["_stat$INODE64"]))
        self.assertEqual((rc, r["variants.no_unix2003_inode64"]), (1, "fail"))

    def test_unix2003_export(self):
        rc, r = run(macho(GOOD), nm(extra=["_fopen$UNIX2003"]))
        self.assertEqual((rc, r["variants.no_unix2003_inode64"]), (1, "fail"))

    def test_missing_printf_domain(self):
        rc, r = run(macho(GOOD), nm(drop=["_register_printf_domain_function"]))
        self.assertEqual((rc, r["printf_domain"]), (1, "fail"))

    def test_missing_xlocale(self):
        rc, r = run(macho(GOOD), nm(drop=["_uselocale"]))
        self.assertEqual((rc, r["xlocale"]), (1, "fail"))

    def test_undefined_import_is_not_an_export(self):
        text = nm(drop=["_uselocale"]) + "                 U _uselocale\n"
        rc, r = run(macho(GOOD), text)
        self.assertEqual((rc, r["xlocale"]), (1, "fail"))

    def test_x86_64_image(self):
        rc, r = run(macho(GOOD, cpu=0x01000007), nm())
        self.assertEqual((rc, r["macho.arm64_dylib"]), (1, "fail"))

    def test_demand(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "m.tsv")
            open(p, "w").write("apps\towner\tkind\tlib\tsymbol\tapp_ids\n"
                               "3\tL05\tc\tx\t_fopen$DARWIN_EXTSN\ta\n"
                               "2\tL05\tc\tx\t_nothere\ta\n1\tL06\tc\tx\t_pthread_self\ta\n")
            got = abi.demand(p, {"_fopen$DARWIN_EXTSN": 1})
        self.assertEqual(got, {"demanded": 2, "exported": 1, "missing": [["_nothere", 2]]})


class Lock(unittest.TestCase):
    def check(self, imp):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "i.json")
            json.dump(imp, open(p, "w"))
            return subprocess.run([sys.executable, "-I", os.path.join(LIBC, "tools", "lock.py"), "check",
                                   os.path.join(LIBC, "import", "darling-libc.lock"), p],
                                  capture_output=True, text=True)

    def lock(self):
        d = json.load(open(os.path.join(LIBC, "import", "darling-libc.lock")))
        d.update(ok=True, errors=[])
        return d

    def test_match(self):
        self.assertEqual(self.check(self.lock()).returncode, 0)

    def test_tree_digest_differs(self):
        d = self.lock()
        d["tree_sha256"] = "0" * 64
        r = self.check(d)
        self.assertEqual(r.returncode, 1)
        self.assertIn("LOCK MISMATCH tree_sha256", r.stdout)

    def test_import_error(self):
        d = self.lock()
        d.update(ok=False, errors=[{"code": "LICENSE_UNKNOWN", "file": "x.c"}])
        self.assertEqual(self.check(d).returncode, 1)


class Overlay(unittest.TestCase):
    def test_overlay_replaces_exactly_the_excluded_files(self):
        spec = json.load(open(os.path.join(LIBC, "import", "darling-libc.json")))
        replaced = sorted(e["glob"] for e in spec["exclude"] if "overlay" in e["reason"])
        root = os.path.join(LIBC, "overlay")
        have = sorted(os.path.relpath(os.path.join(dp, f), root)
                      for dp, _d, fs in os.walk(root) for f in fs)
        self.assertEqual(replaced, have)

    def test_overlay_is_original(self):
        pol = json.load(open(os.path.join(LIBC, "..", "..", "policy", "provenance", "policy.json")))
        markers = [bytes.fromhex(m["hex"]) for m in pol["forbidden_markers"]]
        root = os.path.join(LIBC, "overlay")
        for dp, _d, fs in os.walk(root):
            for f in fs:
                data = open(os.path.join(dp, f), "rb").read()
                self.assertTrue(data.startswith(b"/* SPDX-License-Identifier: Apache-2.0 */"), f)
                for m in markers:
                    self.assertNotIn(m, data, f)

    def test_spec_has_no_blanket_override(self):
        # A '**' override would win over every header grant (last match wins).
        spec = json.load(open(os.path.join(LIBC, "import", "darling-libc.json")))
        self.assertFalse([o for o in spec["overrides"] if o["glob"] in ("**", "*")])


class EvidenceCheck(unittest.TestCase):
    def test_check_rejects_abi_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            check = shutil.copy(Path(LIBC) / "check.sh", root)
            evidence = root / "evidence"
            evidence.mkdir()
            shutil.copy(Path(LIBC) / "evidence/grade.txt", evidence)
            report = evidence / "abi.txt"
            report.write_text("PASS first\nPASS second\n")
            # Avoid recursively running this suite in the copied check.
            (root / "tests").mkdir()
            (root / "tests/test_tools.py").touch()
            env = dict(os.environ, L05_FETCH="0")
            subprocess.run([check], env=env, check=True, capture_output=True)

            report.write_text(report.read_text().replace("PASS ", "FAIL ", 1))
            result = subprocess.run([check], env=env, capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0, result.stdout)
            self.assertNotIn("L05 check: ok", result.stdout)


if __name__ == "__main__":
    unittest.main(verbosity=1, warnings="ignore")
