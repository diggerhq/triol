#!/usr/bin/env python3
"""L05-2 tests: the host build of the probe passes, and wrong layouts fail by name.

Needs clang (LLVM 19) able to target arm64-apple-macos11; no SDK. Original (Apache-2.0)."""
import copy, json, pathlib, re, shutil, subprocess, sys, tempfile, unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))
import check  # noqa: E402

CLANG = [shutil.which("clang") or "clang", "--target=arm64-apple-macos11", "-nostdinc",
         "-S", "-emit-llvm", "-O0"]
ORACLE = json.loads((ROOT / "vectors" / "layout.json").read_text())


def probe(include, *defs):
    with tempfile.TemporaryDirectory() as d:
        ll = pathlib.Path(d) / "probe.ll"
        subprocess.run(CLANG + ["-isystem", str(include), *defs, "-o", str(ll),
                                str(ROOT / "probe" / "probe.c")], check=True)
        out = subprocess.run([sys.executable, "-I", str(ROOT / "tools" / "extract.py"), "ir",
                              str(ll)], check=True, capture_output=True, text=True).stdout
    return json.loads(out)


def mutated_headers(tmp, edit):
    inc = pathlib.Path(tmp) / "inc"
    shutil.copytree(ROOT / "ref-include", inc)
    edit(inc)
    return inc


def fails(obs, exports=None):
    lines, counts = check.check(ORACLE, obs, exports)
    return [l for l in lines if l.startswith("FAIL")], counts


class HostBuild(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.obs = probe(ROOT / "ref-include")

    def test_reference_headers_pass(self):
        bad, counts = fails(self.obs)
        self.assertEqual(bad, [])
        self.assertGreater(counts["PASS"], 200)
        self.assertEqual(counts["PENDING"], 2)  # popen, select

    def test_committed_evidence_matches_rebuild(self):
        ev = json.loads((ROOT / "evidence" / "host-ref.json").read_text())
        self.assertEqual(ev["values"], self.obs["values"])
        self.assertEqual(ev["symbols"], self.obs["symbols"])

    def test_negative_stat_swap_fails_by_field_name(self):
        # Negative control from the brief: swap two stat fields in the headers.
        def swap(inc):
            p = inc / "sys" / "stat.h"
            s = p.read_text()
            a, b = "    uid_t st_uid;\n", "    gid_t st_gid;\n"
            self.assertIn(a + b, s)
            p.write_text(s.replace(a + b, b + a))
        with tempfile.TemporaryDirectory() as tmp:
            obs = probe(mutated_headers(tmp, swap))
        bad, _ = fails(obs)
        self.assertIn("FAIL stat.st_uid.offset: expected 16 observed 20", bad)
        self.assertIn("FAIL stat.st_gid.offset: expected 20 observed 16", bad)
        self.assertTrue(any(l.startswith("FAIL stat: field order differs at st_uid, st_gid")
                            for l in bad), bad)
        self.assertEqual(len([l for l in bad if not l.startswith("FAIL stat")]), 0, bad)

    def test_negative_32bit_inode_headers_fail(self):
        def narrow(inc):
            p = inc / "sys" / "types.h"
            p.write_text(p.read_text().replace("typedef __tirol_u64 ino_t;", "typedef __tirol_u32 ino_t;"))
        with tempfile.TemporaryDirectory() as tmp:
            bad, _ = fails(probe(mutated_headers(tmp, narrow)))
        self.assertIn("FAIL stat.st_ino.size: expected 8 observed 4", bad)

    def test_negative_plain_fopen_fails(self):
        def plain(inc):
            p = inc / "stdio.h"
            p.write_text(p.read_text().replace("FILE *fopen(const char *, const char *) __TIROL_EXTSN(fopen);",
                                               "FILE *fopen(const char *, const char *);"))
        with tempfile.TemporaryDirectory() as tmp:
            bad, _ = fails(probe(mutated_headers(tmp, plain)))
        self.assertEqual(bad, ["FAIL symbol fopen: expected _fopen$DARWIN_EXTSN observed _fopen"])

    def test_negative_inode64_suffix_fails(self):
        def suffix(inc):
            p = inc / "sys" / "stat.h"
            p.write_text(p.read_text().replace("int stat(const char *, struct stat *);",
                                               'int stat(const char *, struct stat *) __asm("_stat$INODE64");'))
        with tempfile.TemporaryDirectory() as tmp:
            bad, _ = fails(probe(mutated_headers(tmp, suffix)))
        self.assertEqual(bad, ["FAIL symbol stat: _stat$INODE64 carries a suffix arm64 never uses"])

    def test_stat64_graded_only_when_declared(self):
        def add(inc, swap):
            p = inc / "sys" / "stat.h"
            s = p.read_text()
            body = s[s.index("struct stat {"):s.index("};", s.index("struct stat {")) + 2]
            s64 = body.replace("struct stat {", "struct stat64 {")
            if swap:
                s64 = s64.replace("    mode_t st_mode;\n    nlink_t st_nlink;\n",
                                  "    nlink_t st_nlink;\n    mode_t st_mode;\n")
            p.write_text(s.replace("#endif\n", s64 + "\n#endif\n"))
        with tempfile.TemporaryDirectory() as tmp:
            same = probe(mutated_headers(tmp, lambda i: add(i, False)), "-DTIROL_PROBE_STAT64")
        with tempfile.TemporaryDirectory() as tmp:
            swapped = probe(mutated_headers(tmp, lambda i: add(i, True)), "-DTIROL_PROBE_STAT64")
        self.assertEqual(fails(same)[0], [])
        bad = fails(swapped)[0]
        self.assertIn("FAIL stat64.st_mode.offset: expected 4 observed 6", bad)
        self.assertIn("FAIL stat64.st_nlink.offset: expected 6 observed 4", bad)


class RecordMutations(unittest.TestCase):
    """Wrong facts in an observed record (as another libc build could produce)."""

    def setUp(self):
        self.obs = json.loads((ROOT / "evidence" / "host-ref.json").read_text())

    def test_file_r_w_swapped(self):
        v = self.obs["values"]
        v["FILE._r.offset"], v["FILE._w.offset"] = 12, 8
        bad, _ = fails(self.obs)
        self.assertIn("FAIL FILE._r.offset: expected 8 observed 12", bad)
        self.assertTrue(any(l.startswith("FAIL FILE: field order differs at _r, _w") for l in bad))

    def test_missing_and_extra_keys(self):
        del self.obs["values"]["tm.tm_gmtoff.offset"]
        self.obs["values"]["tm.tm_extra.offset"] = 56
        bad, _ = fails(self.obs)
        self.assertIn("FAIL tm.tm_gmtoff.offset: missing from probe output (expected 40)", bad)
        self.assertIn("FAIL tm.tm_extra.offset: not in oracle (observed 56)", bad)

    def test_locale_handle_and_signedness(self):
        self.obs["values"]["const.LC_GLOBAL_LOCALE"] = 0
        self.obs["values"]["stat.st_dev.signed"] = 0
        bad, _ = fails(self.obs)
        self.assertIn("FAIL const.LC_GLOBAL_LOCALE: expected 18446744073709551615 observed 0", bad)
        self.assertIn("FAIL stat.st_dev.signed: expected 1 observed 0", bad)

    def test_run_record_dynamic_checks(self):
        run = {"v": 0, "source": {"kind": "run"}, "values": dict(self.obs["values"])}
        run["values"].update(ORACLE["dynamic"])
        bad, counts = fails(run)
        self.assertEqual(bad, [])
        self.assertEqual(counts["NOT-RUN"], 1)  # symbols come from IR only
        run["values"]["dyn.fd_set.fd33.mask"] = 1 << 31
        self.assertEqual(fails(run)[0], ["FAIL dyn.fd_set.fd33.mask: expected 2 observed 2147483648"])

    def test_exports(self):
        names = {n for s in ORACLE["symbols"] for n in s["exports_required"]}
        self.assertEqual(fails(self.obs, names)[0], [])
        bad, _ = fails(self.obs, (names - {"_fopen"}) | {"_readdir$INODE64"})
        self.assertEqual(sorted(bad), ["FAIL export _fopen (fopen) missing",
                                       "FAIL export _readdir$INODE64: suffix arm64 never uses"])

    def test_cli_exit_status(self):
        with tempfile.TemporaryDirectory() as d:
            p = pathlib.Path(d) / "o.json"
            self.obs["values"]["dirent.d_name.offset"] = 24
            p.write_text(json.dumps(self.obs))
            r = subprocess.run([sys.executable, "-I", str(ROOT / "tools" / "check.py"), str(p)],
                               capture_output=True, text=True)
        self.assertEqual(r.returncode, 1)
        self.assertIn("FAIL dirent.d_name.offset: expected 21 observed 24", r.stdout)


if __name__ == "__main__":
    unittest.main(verbosity=2)
