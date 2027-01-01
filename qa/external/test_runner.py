"""D01 self-tests. Linux-runnable: the committed Mac records are checked as data, and the
runner itself is exercised against local fake executables (test configuration only)."""
import copy
import json
import os
import stat
import sys
import tempfile
import unittest
from pathlib import Path

from qa.external import runner as R
from qa.reference import harness as A09

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
CASES = HERE / "cases" / "jq-1.8.2-macos-arm64.json"
EXPECTED = HERE / "expected" / "jq-1.8.2-macos-arm64"
SUMMARY = HERE / "expected" / "jq-1.8.2-macos-arm64.summary.json"
A03_MANIFEST = ROOT / "research" / "targets" / "manifests" / "jq-1.8.2-macos-arm64.json"
SEALED = ROOT / "research" / "targets" / "holdout" / "sealed.json"
HOLDOUT = HERE / "holdout" / "result.json"
# What the commitment scheme lets Git hold about the holdout: hashes, counts, dependency classes.
HOLDOUT_KEYS = {"v", "sealed_id", "status", "blocked_on", "disclosed"}
DISCLOSED_KEYS = {"opening_verified", "results_sha256", "results_files", "cases", "valid", "invalid",
                  "repeat", "sessions", "sessions_identical", "native_status", "host",
                  "dependency_classes", "outcomes", "store"}
FORBIDDEN = ("argv", "stdin_hex", "stdout_hex", "stderr_hex", "fixtures", "project", "tag",
             "asset_url", "nonce", "binary_sha256", "asset_sha256")


def load(p):
    return json.loads(Path(p).read_text())


def fake_exe(d, body):
    p = Path(d) / "fake"
    p.write_text("#!/bin/sh\n" + body + "\n")
    p.chmod(p.stat().st_mode | stat.S_IXUSR)
    return p


def fake_doc(exe, cases):
    return {"v": 0, "corpus": "test", "allowed_differences": [],
            "artifact": {"name": "fake", "sha256": R.sha256_file(exe), "provenance": "test fake"},
            "cases": cases}


def fcase(i, expect, argv=("fake",)):
    return {"id": f"c{i}", "expect": expect, "class": "t", "argv": list(argv), "stdin_hex": "",
            "env": {"PATH": "/usr/bin:/bin"}, "fixtures": [], "timeout_s": 10}


class CommittedMacRecords(unittest.TestCase):
    def setUp(self):
        self.doc = R.load_cases(CASES)

    def test_case_file_pins_a03_binary(self):
        self.assertEqual(self.doc["artifact"]["sha256"], load(A03_MANIFEST)["artifact"]["sha256"])

    def test_counts(self):
        n = {k: sum(c["expect"] == k for c in self.doc["cases"]) for k in ("valid", "invalid")}
        self.assertGreaterEqual(n["valid"], 5)
        self.assertGreaterEqual(n["invalid"], 5)

    def test_every_case_has_a_native_record_matching_it(self):
        names = {p.stem for p in EXPECTED.glob("*.json")}
        self.assertEqual(names, {c["id"] for c in self.doc["cases"]})
        for c in self.doc["cases"]:
            rec = load(EXPECTED / f"{c['id']}.json")
            self.assertEqual(A09.validate(rec), [], c["id"])
            self.assertEqual(rec["capture"]["native_status"], "native")
            self.assertEqual(rec["capture"]["host"]["translated"], "0")
            self.assertEqual(rec["capture"]["host"]["page_size"], "16384")
            self.assertEqual(rec["artifact"]["sha256"], self.doc["artifact"]["sha256"])
            self.assertEqual(rec["input"]["argv"], c["argv"])
            self.assertEqual(rec["input"]["stdin_hex"], c["stdin_hex"])
            self.assertEqual(rec["input"]["fixtures"], c["fixtures"])
            self.assertEqual(R.outcome_class(rec), c["expect"], c["id"])
            self.assertEqual(rec["outcome"]["file_effects"], [], c["id"])

    def test_summary_all_captured_and_hashes_match(self):
        s = load(SUMMARY)
        self.assertEqual(s["native_status"], "native")
        self.assertGreaterEqual(s["repeat"], 2)
        for cid, r in s["cases"].items():
            self.assertEqual(r["result"], "captured", cid)
            rec = load(EXPECTED / f"{cid}.json")
            self.assertEqual(r["record_sha256"], A09.sha256(json.dumps(rec, sort_keys=True).encode()))

    def test_self_compare_passes(self):
        self.assertFalse(any(R.compare_dirs(self.doc, EXPECTED, EXPECTED).values()))

    def test_known_outputs(self):
        rec = load(EXPECTED / "normal-add.json")
        self.assertEqual(bytes.fromhex(rec["outcome"]["stdout_hex"]), b"6\n")


class Negative(unittest.TestCase):
    def setUp(self):
        self.doc = R.load_cases(CASES)
        self.tmp = tempfile.TemporaryDirectory()
        self.obs = Path(self.tmp.name) / "obs"
        self.obs.mkdir()
        for p in EXPECTED.glob("*.json"):
            (self.obs / p.name).write_bytes(p.read_bytes())

    def tearDown(self):
        self.tmp.cleanup()

    def mutate(self, cid, fn):
        rec = load(self.obs / f"{cid}.json")
        fn(rec)
        (self.obs / f"{cid}.json").write_text(json.dumps(rec))
        return R.compare_dirs(self.doc, EXPECTED, self.obs)

    def test_one_stdout_byte_fails(self):
        def f(r):
            b = bytearray(bytes.fromhex(r["outcome"]["stdout_hex"]))
            b[0] ^= 1
            r["outcome"]["stdout_hex"] = b.hex()
        res = self.mutate("normal-add", f)
        self.assertTrue(res["normal-add"][0].startswith("stdout differs at byte 0"))
        self.assertEqual(sum(bool(v) for v in res.values()), 1)

    def test_exit_code_fails(self):
        res = self.mutate("fail-halt-error-7", lambda r: r["outcome"].update(exit=1))
        self.assertIn("exit differs", res["fail-halt-error-7"][0])

    def test_rebuilt_substitute_fails(self):
        res = self.mutate("normal-add", lambda r: r["artifact"].update(sha256="0" * 64))
        self.assertTrue(any("rebuilt substitute" in d for d in res["normal-add"]))

    def test_non_native_observation_is_still_compared_but_pending_cannot_claim_native(self):
        res = self.mutate("normal-add", lambda r: r["capture"]["host"].update(translated="1"))
        self.assertTrue(any("native claimed" in d for d in res["normal-add"]))

    def test_missing_and_extra_records_fail(self):
        (self.obs / "normal-add.json").unlink()
        (self.obs / "bonus.json").write_text("{}")
        res = R.compare_dirs(self.doc, EXPECTED, self.obs)
        self.assertEqual(res["normal-add"], ["no observed record"])
        self.assertEqual(res["bonus"], ["observed record not in case file"])

    def test_undeclared_difference_class_rejected(self):
        d = copy.deepcopy(load(CASES))
        d["allowed_differences"] = ["stderr"]
        p = Path(self.tmp.name) / "c.json"
        p.write_text(json.dumps(d))
        with self.assertRaises(R.EvalError):
            R.load_cases(p)

    def test_too_few_invalid_cases_rejected(self):
        d = copy.deepcopy(load(CASES))
        d["cases"] = [c for c in d["cases"] if c["expect"] == "valid"] + \
                     [c for c in d["cases"] if c["expect"] == "invalid"][:4]
        p = Path(self.tmp.name) / "c.json"
        p.write_text(json.dumps(d))
        with self.assertRaises(R.EvalError):
            R.load_cases(p)


@unittest.skipIf(sys.platform == "win32", "needs /bin/sh")
class RunnerOnFakes(unittest.TestCase):
    """The capture path on local fakes: records are pending (never native) off Darwin."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.d = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def test_wrong_binary_refused(self):
        exe = fake_exe(self.d, "exit 0")
        doc = fake_doc(exe, [fcase(i, "valid") for i in range(5)] + [fcase(9, "invalid")])
        doc["artifact"]["sha256"] = "1" * 64
        with self.assertRaises(R.EvalError):
            R.capture(doc, exe, self.d / "out", repeat=1)

    def test_class_mismatch_and_pass(self):
        exe = fake_exe(self.d, 'echo "$1"; [ "$1" = ok ]')
        doc = fake_doc(exe, [fcase(1, "valid", ("fake", "ok")), fcase(2, "invalid", ("fake", "bad")),
                             fcase(3, "invalid", ("fake", "ok"))])
        s = R.capture(doc, exe, self.d / "out", repeat=2)
        self.assertEqual(s["cases"]["c1"]["result"], "captured")
        self.assertEqual(s["cases"]["c2"]["result"], "captured")
        self.assertEqual(s["cases"]["c3"]["result"], "class-mismatch")
        rec = load(self.d / "out" / "records" / "c1.json")
        self.assertEqual(rec["capture"]["native_status"], "native" if sys.platform == "darwin" else "pending")
        self.assertEqual(A09.validate(rec), [])

    def test_flaky_detected(self):
        exe = fake_exe(self.d, 'od -An -N8 -tx1 /dev/urandom')
        s = R.capture(fake_doc(exe, [fcase(1, "valid")]), exe, self.d / "out", repeat=2)
        self.assertEqual(s["cases"]["c1"]["result"], "flaky")

    def test_digest_is_order_independent_and_content_sensitive(self):
        a = self.d / "a"
        a.mkdir()
        (a / "x").write_text("1")
        (a / "y").write_text("2")
        h1 = R.digest(a)
        (a / "y").write_text("3")
        self.assertNotEqual(h1, R.digest(a))


class HoldoutDisclosure(unittest.TestCase):
    def test_commitment_matches_a03(self):
        self.assertEqual(load(HOLDOUT)["sealed_id"], load(SEALED)["sealed_id"])

    def test_only_allowed_fields(self):
        h = load(HOLDOUT)
        self.assertLessEqual(set(h), HOLDOUT_KEYS)
        self.assertLessEqual(set(h["disclosed"]), DISCLOSED_KEYS)
        text = json.dumps(h)
        for word in FORBIDDEN:
            self.assertNotIn(f'"{word}"', text)

    def test_status_is_honest(self):
        h = load(HOLDOUT)
        self.assertIn(h["status"], ("blocked", "captured", "failed"))
        if h["status"] == "captured":
            self.assertTrue(h["disclosed"]["opening_verified"])
            self.assertEqual(h["disclosed"]["native_status"], "native")
            self.assertGreaterEqual(h["disclosed"]["valid"], 5)
            self.assertGreaterEqual(h["disclosed"]["invalid"], 5)
            self.assertTrue(h["disclosed"]["sessions_identical"])
            self.assertEqual(sum(h["disclosed"]["outcomes"].values()), h["disclosed"]["cases"])
            self.assertEqual(h["disclosed"]["valid"], h["disclosed"]["outcomes"]["exit_0"])

    @unittest.skipUnless(os.environ.get("TIROL_HOLDOUT_OPENING"), "evaluator-only: needs the private opening")
    def test_no_opening_value_in_tree(self):
        opening = load(os.environ["TIROL_HOLDOUT_OPENING"])
        needles = []
        for k, v in opening.items():
            for item in (v if isinstance(v, list) else [v]):
                if isinstance(item, str):
                    needles += [item, item.rsplit("/", 1)[-1]]
        needles.append(opening["project"].split("/")[-1])
        needles = {n.lower() for n in needles if len(n) >= 6}
        for p in HERE.rglob("*"):
            if p.is_file() and "__pycache__" not in p.parts:
                text = p.read_bytes().decode("utf-8", "replace").lower()
                leaked = any(n in text for n in needles)
                self.assertFalse(leaked, f"{p.name} leaks a holdout opening value")

    def test_no_holdout_vectors_in_tree(self):
        for p in HERE.rglob("*"):
            if p.is_file() and "holdout" in p.parts and p != HOLDOUT:
                self.fail(f"unexpected holdout file {p}")


if __name__ == "__main__":
    unittest.main()
