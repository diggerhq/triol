"""P03 grader tests. Guest-shaped reports here are test fixtures built from the recorded Mac
results; they exercise the grader and never stand in for a guest run."""
import copy
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import benchmark as b  # noqa: E402


def guest(variant, condition, **host):
    r = copy.deepcopy(b.mac_reference(variant))
    r["executor"] = {"kind": b.GUEST, "guest_boot_id": "fixture"}
    r["host"] = dict({"os": "darwin", "tirol": True, "native_reference": False, "tools": r["host"]["tools"]}, **host)
    r["cache"] = {"condition": condition, "hits": 0 if condition == "cold" else 3}
    return r


class Reports:
    def __init__(self):
        self.dir = tempfile.mkdtemp(prefix="p03-test-")
        for c in b.CONDITIONS:
            for v in b.VARIANTS:
                self.put(c, v, guest(v, c))

    def put(self, c, v, r):
        b.dump(r, os.path.join(self.dir, "%s-%s.json" % (c, v)))

    def edit(self, c, v, fn):
        p = os.path.join(self.dir, "%s-%s.json" % (c, v))
        r = b.load(p)
        fn(r)
        b.dump(r, p)

    def grade(self):
        return b.grade(self.dir)

    def close(self):
        shutil.rmtree(self.dir)


def case(s, c, v):
    return next(k for k in s["detail"] if k["condition"] == c and k["variant"] == v)


class Grader(unittest.TestCase):
    def setUp(self):
        self.r = Reports()

    def tearDown(self):
        self.r.close()

    def test_plan_counts_every_step(self):
        self.assertEqual(len(b.plan()), 2 * (3 + 2 + 3 + 2))

    def test_fixture_guest_run_meets_acceptance(self):
        s = self.r.grade()
        self.assertEqual(s["acceptance"], "met", json.dumps(s["detail"], indent=1)[:2000])
        self.assertEqual(s["cases"]["pass"], 6)

    def test_mac_reports_are_consistent(self):
        for v in b.VARIANTS:
            self.assertEqual(b.workload.compare(b.mac_reference(v, "a"), b.mac_reference(v, "b")), [])

    # -- negative controls

    def test_skipped_step_counted_as_success_is_rejected(self):
        def skip_test(r):
            r["stages"] = r["stages"][:2]      # test stage never ran
            r["stages"][-1]["markers"] = []    # but the report still says pass
        self.r.edit("cold", "pass", skip_test)
        k = case(self.r.grade(), "cold", "pass")
        self.assertEqual(k["status"], "fail")
        self.assertTrue(any("unacknowledged skip" in p for p in k["problems"]), k["problems"])

    def test_stage_flagged_skipped_is_rejected(self):
        self.r.edit("warm", "pass", lambda r: r["stages"][1].update(skipped=True))
        s = self.r.grade()
        self.assertEqual(case(s, "warm", "pass")["status"], "fail")
        self.assertEqual(s["acceptance"], "not met")

    def test_host_build_shortcut_is_rejected(self):
        self.r.put("cold", "pass", guest("pass", "cold", os="linux", tirol=False))
        k = case(self.r.grade(), "cold", "pass")
        self.assertEqual(k["status"], "fail")
        self.assertTrue(any("host shortcut" in p for p in k["problems"]))

    def test_native_mac_result_is_not_guest_evidence(self):
        self.r.put("cold", "pass", b.mac_reference("pass"))
        self.assertEqual(case(self.r.grade(), "cold", "pass")["status"], "fail")

    def test_failure_that_did_not_fail_is_rejected(self):
        # mutation silently dropped: the failing variant built fine
        r = guest("pass", "cold")
        r["variant"] = "fail-test"
        self.r.put("cold", "fail-test", r)
        self.assertEqual(case(self.r.grade(), "cold", "fail-test")["status"], "fail")

    def test_unusable_artifact_is_rejected(self):
        def linux_gzip(r):
            r["semantics"][0]["stdout"] = r["semantics"][0]["stdout"].replace("0013", "0003", 1)
        self.r.edit("cold", "pass", linux_gzip)
        k = case(self.r.grade(), "cold", "pass")
        self.assertEqual(k["status"], "fail")
        self.assertTrue(any("not usable" in p for p in k["problems"]))

    def test_artifacts_not_rerun_is_rejected(self):
        self.r.edit("cold", "pass", lambda r: r.update(semantics=[]))
        self.assertEqual(case(self.r.grade(), "cold", "pass")["status"], "fail")

    def test_same_toolchain_needs_identical_bytes(self):
        self.r.edit("cold", "pass", lambda r: r["artifacts"][0].update(sha256="0" * 64))
        self.assertEqual(case(self.r.grade(), "cold", "pass")["status"], "fail")

    def test_other_toolchain_records_byte_difference(self):
        def other_cc(r):
            r["host"]["tools"]["cc"]["version"] = "guest clang 0"
            r["artifacts"][0]["sha256"] = "0" * 64
        self.r.edit("cold", "pass", other_cc)
        self.r.edit("warm", "pass", other_cc)
        k = case(self.r.grade(), "cold", "pass")
        self.assertEqual(k["status"], "pass", k["problems"])
        self.assertIn("artifact bytes differ from Mac", k["notes"])
        self.r.edit("warm", "pass", lambda r: r["artifacts"][0].update(sha256="1" * 64))
        self.assertEqual(case(self.r.grade(), "cold", "pass")["status"], "flaky")  # not reproducible

    def test_cold_warm_disagreement_is_flaky(self):
        self.r.edit("warm", "fail-test", lambda r: r["stages"][2].update(stdout_sha256="1" * 64))
        s = self.r.grade()
        self.assertEqual(case(s, "warm", "fail-test")["status"], "fail")
        self.r.edit("warm", "fail-test", lambda r: r["stages"][2].update(
            stdout_sha256=b.mac_reference("fail-test")["stages"][2]["stdout_sha256"]))
        self.r.edit("warm", "fail-test", lambda r: r["stages"][0].update(seconds=99.0))
        self.assertEqual(case(self.r.grade(), "warm", "fail-test")["status"], "pass")  # timing ignored

    def test_cold_pass_warm_fail_is_flaky_not_pass(self):
        self.r.edit("warm", "pass", lambda r: r.update(verdict="fail", failed_stage="test"))
        s = self.r.grade()
        self.assertEqual(case(s, "cold", "pass")["status"], "flaky")
        self.assertEqual(case(s, "warm", "pass")["status"], "fail")
        self.assertEqual(s["acceptance"], "not met")

    def test_warm_without_cache_hits_is_rejected(self):
        self.r.edit("warm", "pass", lambda r: r["cache"].update(hits=0))
        self.assertEqual(case(self.r.grade(), "warm", "pass")["status"], "fail")

    def test_missing_report_is_blocked_not_pass(self):
        os.remove(os.path.join(self.r.dir, "warm-fail-compile.json"))
        os.remove(os.path.join(self.r.dir, "warm-fail-test.json"))
        s = self.r.grade()
        self.assertEqual(case(s, "warm", "fail-compile")["status"], "blocked")
        self.assertEqual(s["acceptance"], "not met")

    def test_network_not_denied_is_rejected(self):
        self.r.edit("cold", "fail-compile", lambda r: r.update(network_denied=False))
        self.assertEqual(case(self.r.grade(), "cold", "fail-compile")["status"], "fail")

    def test_unknown_executor_is_rejected(self):
        self.r.edit("cold", "pass", lambda r: r.update(executor={"kind": "host-make"}))
        self.assertEqual(case(self.r.grade(), "cold", "pass")["status"], "fail")


class Executors(unittest.TestCase):
    def run_cli(self, executor, *extra):
        t = tempfile.mkdtemp(prefix="p03-cli-")
        try:
            subprocess.run([sys.executable, os.path.join(HERE, "benchmark.py"), "run", "--executor", executor,
                            "--work", os.path.join(t, "w"), "--out", os.path.join(t, "o")] + list(extra),
                           check=True, capture_output=True)
            return b.load(os.path.join(t, "o", "grade.json"))
        finally:
            shutil.rmtree(t)

    def test_stub_replay_never_passes(self):
        s = self.run_cli("stub-replay")
        self.assertEqual(s["cases"]["pass"], 0)
        self.assertEqual(s["acceptance"], "not met")
        self.assertTrue(all(k.get("would_grade") == "pass" for k in s["detail"]))

    def test_guest_path_reports_p02_refusal(self):
        s = self.run_cli("guest")
        self.assertEqual(s["steps"]["blocked"], 20)
        self.assertEqual(s["cases"]["pass"], 0)
        if not os.path.exists(b.EXECUTOR):
            self.assertEqual(s["blocked_by_owner"], [{"owner": "P02", "blocked_steps": 20}])
        else:   # P02 on base refuses real programs until C06 and the F09 VFS mount land
            self.assertEqual({o["owner"] for o in s["blocked_by_owner"]}, {"C06", "F09"})

    def test_stub_blocked_ranking(self):
        s = self.run_cli("stub-blocked")
        ranked = {x["capability"]: x["blocked_steps"] for x in s["blocked_by_capability"]}
        self.assertEqual(ranked["job_api"], 20)
        self.assertEqual(ranked["toolchain"], 12)   # configure + build, both conditions, 3 variants
        self.assertEqual(ranked["public_cli"], 4)   # probes only
        counts = [x["blocked_steps"] for x in s["blocked_by_capability"]]
        self.assertEqual(counts, sorted(counts, reverse=True))

    def test_accepting_an_owner_removes_it_from_ranking(self):
        s = self.run_cli("stub-blocked", "--accepted", "P01,P02,F08")
        owners = {x["owner"] for x in s["blocked_by_owner"]}
        self.assertNotIn("P02", owners)
        self.assertNotIn("F08", owners)
        self.assertIn("F06", owners)


class FakeP02(unittest.TestCase):
    """exec_guest against stand-in executors: each P02 outcome maps to blocked or unsupported,
    never to pass."""
    def setUp(self):
        self.t = tempfile.mkdtemp(prefix="p03-fake-")
        self.saved = b.EXECUTOR

    def tearDown(self):
        b.EXECUTOR = self.saved
        shutil.rmtree(self.t)

    def go(self, body):
        b.EXECUTOR = os.path.join(self.t, "executor.py")
        with open(b.EXECUTOR, "w") as f:
            f.write("import json, os, sys\nout = sys.argv[sys.argv.index('--out') + 1]\n" + body)
        req = b.request("pass", "cold", os.path.join(self.t, "cache"), os.path.join(self.t, "out"))
        return b.grade_case(b.exec_guest(req), "pass", "cold"), req

    def test_refusal_is_blocked_with_named_capabilities(self):
        k, req = self.go("sys.stderr.write('executor: blocked: needs C06 (guest exec) and F09 mount')\nsys.exit(3)\n")
        self.assertEqual(k["status"], "blocked")
        self.assertEqual(k["steps"]["configure"]["missing"], ["dynamic_exec", "job_storage"])
        sent = b.load(os.path.join(req["out"], "request.json"))
        self.assertEqual(sent["argv"], b.JOB["stages"][0]["argv"])

    def test_crash_without_result_is_blocked(self):
        k, _ = self.go("sys.exit(1)\n")
        self.assertEqual(k["status"], "blocked")

    def test_raw_p02_success_is_unsupported_not_pass(self):
        k, _ = self.go("os.makedirs(out, exist_ok=True)\n"
                       "json.dump({'verdict': 'success'}, open(os.path.join(out, 'result.json'), 'w'))\n")
        self.assertEqual(k["status"], "unsupported")


if __name__ == "__main__":
    unittest.main()
