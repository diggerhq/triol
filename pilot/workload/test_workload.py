#!/usr/bin/env python3
"""P01 self-tests: committed Mac evidence, the job contract and negative controls.

Linux-only tests never claim Mac evidence. Set P01_TARBALL to a verified zlib-1.3.1.tar.gz
to also run the job itself on this host (check.sh does that when it can fetch).
"""
import copy
import hashlib
import io
import json
import os
import shutil
import sys
import tarfile
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import workload as W  # noqa: E402

EVIDENCE = os.path.join(HERE, "evidence")


def rewrite(path, fn):
    with open(path) as f:
        data = json.load(f)
    fn(data)
    with open(path, "w") as f:
        json.dump(data, f, indent=1, sort_keys=True)
        f.write("\n")


class Evidence(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.ev = os.path.join(self.tmp, "evidence")
        shutil.copytree(EVIDENCE, self.ev)
        self.job = W.load(W.JOB)

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def result(self, session, variant):
        return os.path.join(self.ev, "mac", session, variant, "result.json")

    def reseal(self, job):
        """Update job.json hashes after a tamper, to reach the deeper checks."""
        for run in job["reference"]["runs"]:
            run["sha256"] = W.sha256_file(os.path.join(self.ev, run["result"]))

    def test_committed_evidence_verifies(self):
        self.assertEqual(W.verify(EVIDENCE), [])

    def test_two_sessions_per_variant_identical(self):
        for v in ("pass", "fail-test", "fail-compile"):
            a, b = W.load(self.result("a", v)), W.load(self.result("b", v))
            self.assertEqual(W.compare(a, b), [], v)

    def test_reference_facts(self):
        ref = self.job["reference"]
        self.assertEqual(ref["host"]["hw.pagesize"], "16384")
        self.assertEqual(ref["host"]["sysctl.proc_translated"], "0")
        self.assertTrue(all(o["key"].startswith("p01/") for o in ref["store"]["objects"]))
        for a, o in zip(ref["artifacts"], ref["store"]["objects"]):
            self.assertEqual(o["key"], "p01/" + a["sha256"])

    def test_edited_exit_caught_by_hash(self):
        rewrite(self.result("a", "fail-test"), lambda r: r["stages"][-1].update(exit=0))
        self.assertTrue(any("sha256 does not match" in p for p in W.verify(self.ev, self.job)))

    def test_edited_exit_caught_even_when_resealed(self):
        rewrite(self.result("a", "fail-test"), lambda r: r["stages"][-1].update(exit=0))
        self.reseal(self.job)
        probs = W.verify(self.ev, self.job)
        self.assertTrue(any("last stage should exit non-zero" in p for p in probs), probs)
        self.assertTrue(any("sessions differ" in p for p in probs), probs)

    def test_substituted_artifact_rejected(self):
        rewrite(self.result("b", "pass"), lambda r: r["artifacts"][1].update(sha256="0" * 64))
        self.reseal(self.job)
        self.assertTrue(any("artifacts differ" in p for p in W.verify(self.ev, self.job)))

    def test_linux_host_is_not_reference(self):
        rewrite(self.result("a", "pass"), lambda r: r["host"].update(native_reference=False))
        self.reseal(self.job)
        self.assertTrue(any("not captured on a native" in p for p in W.verify(self.ev, self.job)))

    def test_single_session_is_not_enough(self):
        self.job["reference"]["runs"] = [r for r in self.job["reference"]["runs"]
                                         if not (r["session"] == "b" and "fail-compile" in r["result"])]
        self.assertTrue(any("fail-compile has 1 reference sessions" in p for p in W.verify(self.ev, self.job)))

    def test_missing_marker_rejected(self):
        rewrite(self.result("a", "fail-compile"), lambda r: r["stages"][-1].update(markers=[]))
        self.reseal(self.job)
        self.assertTrue(any("markers" in p for p in W.verify(self.ev, self.job)))

    def test_mutable_source_rejected(self):
        job = copy.deepcopy(self.job)
        job["source"]["commit"] = "v1.3.1"
        self.assertTrue(any("pinned" in p for p in W.verify(self.ev, job)))

    def test_slow_stage_rejected(self):
        rewrite(self.result("a", "pass"), lambda r: r["stages"][1].update(seconds=10000.0))
        self.reseal(self.job)
        self.assertTrue(any("took" in p for p in W.verify(self.ev, self.job)))


class Contract(unittest.TestCase):
    def setUp(self):
        self.job = W.load(W.JOB)
        self.pass_res = W.load(os.path.join(EVIDENCE, "mac", "a", "pass", "result.json"))

    def test_compare_ignores_timing_and_host(self):
        b = copy.deepcopy(self.pass_res)
        b["stages"][0]["seconds"] += 5
        b["host"] = {}
        self.assertEqual(W.compare(self.pass_res, b), [])

    def test_compare_detects_output_change(self):
        b = copy.deepcopy(self.pass_res)
        b["stages"][2]["stdout_sha256"] = "0" * 64
        self.assertNotEqual(W.compare(self.pass_res, b), [])

    def test_pass_result_does_not_meet_failure_expectations(self):
        for v in self.job["variants"]:
            if v["id"] != "pass":
                self.assertNotEqual(W.check_expectation(self.pass_res, v), [], v["id"])

    def test_variant_tree_hashes_are_distinct(self):
        hashes = [v["tree_sha256"] for v in self.job["variants"]]
        self.assertEqual(len(set(hashes)), len(hashes))
        self.assertEqual(hashes[0], self.job["source"]["tree_sha256"])

    def test_bad_mutation_anchor_refused(self):
        d = tempfile.mkdtemp()
        try:
            with open(os.path.join(d, "f.c"), "w") as f:
                f.write("nothing here\n")
            with self.assertRaises(W.JobError):
                W.apply_mutation(d, {"kind": "replace", "file": "f.c", "old": "return ZLIB_VERSION;", "new": "x"})
        finally:
            shutil.rmtree(d)

    def test_wrong_tarball_refused(self):
        d = tempfile.mkdtemp()
        try:
            t = os.path.join(d, "zlib-1.3.1.tar.gz")
            with open(t, "wb") as f:
                f.write(b"not zlib")
            with self.assertRaisesRegex(W.JobError, "digest"):
                W.run_variant("pass", t, os.path.join(d, "w"), os.path.join(d, "o"), False)
        finally:
            shutil.rmtree(d)

    def test_path_traversal_tar_refused(self):
        d = tempfile.mkdtemp()
        try:
            t = os.path.join(d, "evil.tar.gz")
            with tarfile.open(t, "w:gz") as tf:
                info = tarfile.TarInfo("../escape")
                info.size = 1
                tf.addfile(info, io.BytesIO(b"x"))
            with self.assertRaisesRegex(W.JobError, "refusing"):
                W.safe_extract(t, os.path.join(d, "x"))
        finally:
            shutil.rmtree(d)


@unittest.skipUnless(os.environ.get("P01_TARBALL"), "P01_TARBALL not set")
class HostRun(unittest.TestCase):
    """Runs the job on this (non-reference) host: expectations must hold, outcome must repeat."""

    def test_variants_meet_expectations_twice(self):
        job = W.load(W.JOB)
        tmp = tempfile.mkdtemp()
        try:
            for v in job["variants"]:
                results = []
                for s in ("a", "b"):
                    res = W.run_variant(v["id"], os.environ["P01_TARBALL"], os.path.join(tmp, "w-%s-%s" % (s, v["id"])),
                                        os.path.join(tmp, "o-%s-%s" % (s, v["id"])), False)
                    self.assertEqual(W.check_expectation(res, v), [], (v["id"], s))
                    self.assertEqual(res["tree_sha256"], v["tree_sha256"])
                    results.append(res)
                self.assertEqual(W.compare(*results), [], v["id"])
                if v["id"] == "pass" and sys.platform != "darwin":
                    # a Linux build is never the reference: its artifacts differ
                    self.assertNotEqual(results[0]["artifacts"], job["reference"]["artifacts"])
        finally:
            shutil.rmtree(tmp)


if __name__ == "__main__":
    unittest.main()
