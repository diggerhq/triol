"""D02 host tests: the comparison runner on small fake executables. No network, no Modal, no Mac.

Positive: a fake exe that reproduces the expected records passes, cold and warm samples are recorded.
Negative: a wrong hash without --control is refused, a one-byte stdout change fails, a changed exit
fails, flaky output is flagged, a signal death stays a signal, a missing expected record fails, and
a control may not use the pinned artifact.
"""
import hashlib
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT))

from qa.reference import harness as A09  # noqa: E402
from research.comparison.tools import altrun  # noqa: E402
from research.comparison.stubs import d01_record as STUB  # noqa: E402

FAKE = """#!/bin/sh
# fake jq: echo stdin, add a marker from the argument, exit with the requested code
cat
case "$1" in
  out:*) printf '%s\\n' "${1#out:}" ;;
  err:*) printf '%s\\n' "${1#err:}" >&2; exit 5 ;;
  flaky) date +%N ;;
  kill) kill -9 $$ ;;
esac
"""


def case(cid, arg, expect="valid"):
    return {"id": cid, "expect": expect, "class": "t", "argv": ["jq", arg], "stdin_hex": b"{}".hex(),
            "env": {}, "fixtures": [], "timeout_s": 10}


class AltRunTest(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="d02-test-"))
        self.exe = self.tmp / "fakejq"
        self.exe.write_text(FAKE)
        self.exe.chmod(0o755)
        self.sha = hashlib.sha256(self.exe.read_bytes()).hexdigest()
        self.cases = ([case("ok", "out:hello"), case("bad", "err:boom", "invalid")]
                      + [case(f"v{i}", f"out:{i}") for i in range(4)]
                      + [case(f"i{i}", f"err:{i}", "invalid") for i in range(4)])
        self.write_cases(self.cases, self.sha)
        self.expected = self.tmp / "expected"
        self.expected.mkdir()
        self.make_expected(self.cases, self.exe)

    def write_cases(self, cases, sha):
        self.cases_path = self.tmp / "cases.json"
        self.doc = {"v": 0, "corpus": "test", "allowed_differences": [], "cases": cases,
                    "artifact": {"name": "fakejq", "sha256": sha, "provenance": "test"}}
        self.cases_path.write_text(json.dumps(self.doc))

    def make_expected(self, cases, exe):
        info = A09.host_info()
        for c in cases:
            outcome, raw, pids = A09.execute(exe, c)
            rec = altrun.make_record(self.doc, c, self.sha, outcome, raw, pids, info)
            (self.expected / f"{c['id']}.json").write_text(json.dumps(rec))

    def run_alt(self, exe=None, **kw):
        kw.setdefault("repeat", 3)
        return altrun.run("test", self.cases_path, self.expected, exe or self.exe, self.tmp / "out", **kw)

    def test_positive_pass_with_samples(self):
        s = self.run_alt()
        self.assertEqual(s["counts"], {"pass": 10, "fail": 0, "flaky": 0})
        ok = s["cases"]["ok"]
        self.assertEqual(len(ok["warm"]), 2)
        self.assertTrue(ok["cold"]["first_in_sandbox"])
        self.assertFalse(ok["warm"][0]["first_in_sandbox"])
        for k in ("wall_s", "maxrss_kib", "harness_wall_s"):
            self.assertIsNotNone(ok["cold"][k])
        self.assertEqual(s["cases"]["bad"]["exit"], 5)

    def test_prefix_launcher_passes(self):
        s = self.run_alt(prefix=["/bin/sh"])  # a runtime that takes the binary as its first argument
        self.assertEqual(s["counts"]["pass"], 10)

    def test_wrong_hash_refused(self):
        other = self.tmp / "other"
        other.write_text(FAKE + "# rebuilt substitute\n")
        other.chmod(0o755)
        with self.assertRaises(altrun.AltError):
            self.run_alt(exe=other)

    def test_control_needs_other_artifact(self):
        with self.assertRaises(altrun.AltError):
            self.run_alt(control=True)

    def test_control_ignores_only_hash(self):
        other = self.tmp / "other"
        other.write_text(FAKE + "# control build\n")
        other.chmod(0o755)
        s = self.run_alt(exe=other, control=True)
        self.assertEqual(s["counts"]["pass"], 10)
        self.assertTrue(s["control"])

    def test_one_byte_stdout_change_fails(self):
        self.cases[0]["argv"] = ["jq", "out:hellp"]
        self.write_cases(self.cases, self.sha)
        s = self.run_alt()
        self.assertEqual(s["cases"]["ok"]["status"], "fail")
        self.assertTrue(any("input differs" in d or "stdout differs" in d for d in s["cases"]["ok"]["first_divergence"]))

    def test_changed_exit_fails(self):
        exp = json.loads((self.expected / "bad.json").read_text())
        exp["outcome"]["exit"] = 6
        (self.expected / "bad.json").write_text(json.dumps(exp))
        s = self.run_alt()
        self.assertEqual(s["cases"]["bad"]["status"], "fail")
        self.assertIn("exit differs", s["cases"]["bad"]["first_divergence"][0])

    def test_flaky_flagged(self):
        c = case("flaky", "flaky")
        self.cases.append(c)
        self.write_cases(self.cases, self.sha)
        self.make_expected([c], self.exe)
        s = self.run_alt()
        self.assertEqual(s["cases"]["flaky"]["status"], "flaky")

    def test_signal_kept(self):
        c = case("kill", "kill", "invalid")
        self.cases.append(c)
        self.write_cases(self.cases, self.sha)
        s = self.run_alt()
        self.assertEqual(s["cases"]["kill"]["signal"], 9)
        self.assertIsNone(s["cases"]["kill"]["exit"])
        self.assertEqual(s["cases"]["kill"]["first_divergence"], ["no expected record"])

    def test_too_few_invalid_cases_refused(self):
        self.write_cases([c for c in self.cases if c["id"] != "bad"], self.sha)
        with self.assertRaises(Exception):
            self.run_alt()

    def test_report_row(self):
        from research.comparison.tools import report
        s = self.run_alt()
        row = report.system_row(self.tmp / "out" / "summary.json")
        self.assertEqual(row["counts"]["pass"], 10)
        self.assertEqual(row["failures"], {})
        self.assertIsNotNone(row["warm_median_s"])
        self.assertEqual(row["first_exec_in_sandbox_s"], s["cases"]["ok"]["cold"]["wall_s"])

    def test_repeat_one_refused(self):
        with self.assertRaises(altrun.AltError):
            self.run_alt(repeat=1)

    def test_stub_matches_real_d01(self):
        """The D01 stub must build the same record as qa.external.runner (skipped until D01 is present)."""
        try:
            from qa.external import runner as real
        except ImportError:
            self.skipTest("qa.external.runner (D01) not merged")
        info = A09.host_info()
        outcome, raw, pids = A09.execute(self.exe, self.cases[0])
        a = STUB.make_record(A09, self.doc, self.cases[0], self.sha, outcome, raw, pids, info, None)
        b = real.make_record(self.doc, self.cases[0], self.sha, outcome, raw, pids, info, None)
        self.assertEqual(a, b)
        self.assertEqual(real.load_cases(self.cases_path)["cases"], STUB.load_cases_doc(self.doc)["cases"])


if __name__ == "__main__":
    unittest.main()
