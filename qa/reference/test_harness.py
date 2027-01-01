"""Host self-tests for the A09 capture harness. Run: python3 -m unittest -v qa.reference.test_harness"""
import copy
import json
from pathlib import Path
import shutil
import tempfile
import unittest

from qa.reference import harness as h


class Built(unittest.TestCase):
    """Build the probes once and capture every case once for the whole class."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = Path(tempfile.mkdtemp(prefix="a09-test-"))
        cls.built = h.build(cls.tmp / "bin")
        cls.cases = {c["id"]: c for c in h.load_cases()}
        cls.summary = h.capture(list(cls.cases.values()), cls.built, cls.tmp / "run", repeat=2)
        cls.records = {cid: json.loads((cls.tmp / "run" / "records" / f"{cid}.json").read_text())
                       for cid in cls.cases}

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp, ignore_errors=True)

    def stdout(self, cid):
        return bytes.fromhex(self.records[cid]["outcome"]["stdout_hex"])

    def rerun(self, cid):
        case = self.cases[cid]
        probe = self.built[case["probe"]]
        outcome, raw, pids = h.execute(probe["path"], case)
        return h.make_record(case, probe, outcome, raw, pids, h.host_info(), h.compiler_version("cc"))


class Positive(Built):
    def test_every_case_is_reproducible(self):
        for cid, r in self.summary["cases"].items():
            self.assertEqual(r["result"], "captured", (cid, r))

    def test_records_validate(self):
        for cid, rec in self.records.items():
            self.assertEqual(h.validate(rec), [], cid)

    def test_independent_rerun_matches(self):
        for cid in self.cases:
            self.assertEqual(h.compare(self.records[cid], self.rerun(cid)), [], cid)

    def test_calls_probe_reports_errors(self):
        rec = self.records["calls-basic"]
        self.assertEqual(rec["outcome"]["exit"], 37)
        out = self.stdout("calls-basic")
        self.assertIn(b"writebad -1 EBADF 9\n", out)
        self.assertIn(b"openmissing -1 ENOENT 2\n", out)
        self.assertIn(b"self [pid SELF] again [pid SELF]\nparent [pid RUNNER]\n", out)
        self.assertEqual(bytes.fromhex(rec["outcome"]["stderr_hex"]), b"stderr line\n")

    def test_explicit_argv_env_and_binary_stdin(self):
        out = self.stdout("io-argv-env-stdin")
        self.assertTrue(out.startswith(b"argc 4\narg alpha\narg two words\narg \n"))
        env = sorted(l for l in out.split(b"\n") if l.startswith(b"env "))
        self.assertEqual(env, [b"env LANG=C", b"env TIROL_CASE=io"])
        self.assertIn(bytes.fromhex(self.cases["io-argv-env-stdin"]["stdin_hex"]), out)
        self.assertTrue(out.endswith(b"stdin bytes 19\n"))

    def test_environment_is_clean(self):
        self.assertNotIn(b"env ", self.stdout("io-empty-env"))

    def test_fork_pids_normalized_by_relationship(self):
        out = self.stdout("proc-fork-wait")
        self.assertEqual(out, b"child [pid P1] parent [pid SELF]\n"
                              b"parent [pid SELF] reaped [pid P1] exited 5\nwaitnone -1 ECHILD 10\n")
        raw = (self.tmp / "run" / "raw" / "proc-fork-wait.stdout").read_bytes()
        self.assertNotIn(b"SELF", raw, "raw output must stay unnormalized")
        self.assertEqual(h.sha256(raw), self.records["proc-fork-wait"]["raw"]["stdout_sha256"])

    def test_file_effects(self):
        eff = {e["path"]: e for e in self.records["files-effects"]["outcome"]["file_effects"]}
        self.assertEqual(sorted(eff), ["created.txt", "keep.txt", "made", "remove.me"])
        self.assertEqual(eff["created.txt"]["op"], "created")
        self.assertEqual(eff["created.txt"]["sha256"], h.sha256(b"made by probe\n"))
        self.assertEqual(eff["keep.txt"]["op"], "modified")
        self.assertEqual(eff["keep.txt"]["sha256"], h.sha256(b"keep\nappended\n"))
        self.assertEqual(eff["remove.me"]["op"], "deleted")
        self.assertEqual((eff["made"]["op"], eff["made"]["kind"]), ("created", "dir"))

    def test_signal_and_timeout(self):
        s = self.records["signal-term"]["outcome"]
        self.assertEqual((s["exit"], s["signal"], s["timed_out"]), (None, 15, False))
        t = self.records["hang-timeout"]["outcome"]
        self.assertEqual((t["exit"], t["signal"], t["timed_out"]), (None, None, True))

    def test_symlink_probe_unsupported_off_darwin(self):
        rec = self.records["symlink-o-symlink"]
        if rec["capture"]["host"]["os"] == "darwin":
            self.assertEqual(rec["outcome"]["exit"], 0)
            # Hypothesis from the public man pages, unverified until a native run: both opens reach the same path.
            self.assertIn(b"samepath 1 ", self.stdout("symlink-o-symlink"))
        else:
            self.assertEqual(rec["outcome"]["exit"], 77)
            self.assertEqual(self.stdout("symlink-o-symlink"), b"unsupported O_SYMLINK F_GETPATH\n")

    def test_host_is_never_invented(self):
        rec = self.records["calls-basic"]
        self.assertEqual(rec["capture"]["native_status"], h.native_status(h.host_info()))
        if rec["capture"]["host"]["os"] != "darwin":
            self.assertEqual(rec["capture"]["native_status"], "pending")
            self.assertEqual(rec["capture"]["kind"], "host-self-test")


class Negative(Built):
    """Each mutation must be rejected with a specific divergence."""

    def mutated(self, cid, fn):
        rec = copy.deepcopy(self.records[cid])
        fn(rec)
        return h.compare(self.records[cid], rec)

    def flip(self, hexstr, i=0):
        b = bytearray(bytes.fromhex(hexstr))
        b[i] ^= 1
        return b.hex()

    def test_rejects_changed_stderr_byte(self):
        d = self.mutated("calls-basic", lambda r: r["outcome"].update(stderr_hex=self.flip(r["outcome"]["stderr_hex"], 3)))
        self.assertEqual(d, ["stderr differs at byte 3 (expected 12 bytes, observed 12)"])

    def test_rejects_missing_stderr(self):
        d = self.mutated("calls-basic", lambda r: r["outcome"].update(stderr_hex=""))
        self.assertEqual(d, ["stderr differs at byte 0 (expected 12 bytes, observed 0)"])

    def test_rejects_changed_stdout_byte(self):
        d = self.mutated("io-argv-env-stdin", lambda r: r["outcome"].update(stdout_hex=self.flip(r["outcome"]["stdout_hex"], 40)))
        self.assertEqual(len(d), 1)
        self.assertTrue(d[0].startswith("stdout differs at byte 40"))

    def test_rejects_extra_stdout(self):
        d = self.mutated("calls-basic", lambda r: r["outcome"].update(stdout_hex=r["outcome"]["stdout_hex"] + "0a"))
        self.assertEqual(len(d), 1)
        self.assertIn("stdout differs", d[0])

    def test_rejects_changed_exit(self):
        d = self.mutated("calls-basic", lambda r: r["outcome"].update(exit=1))
        self.assertEqual(d, ["exit differs: expected 37, observed 1"])

    def test_rejects_signal_for_exit(self):
        d = self.mutated("signal-term", lambda r: r["outcome"].update(signal=None, exit=0))
        self.assertIn("exit differs: expected None, observed 0", d)
        self.assertIn("signal differs: expected 15, observed None", d)

    def test_rejects_changed_file_effect(self):
        def f(r):
            r["outcome"]["file_effects"][0]["sha256"] = "0" * 64
        self.assertEqual(self.mutated("files-effects", f), ["file_effects differ"])

    def test_rejects_rebuilt_substitute(self):
        d = self.mutated("calls-basic", lambda r: r["artifact"].update(sha256="1" * 64))
        self.assertEqual(d, ["artifact sha256 differs (a rebuilt substitute is never compared)"])

    def test_rejects_changed_input(self):
        d = self.mutated("io-argv-env-stdin", lambda r: r["input"]["env"].update(EXTRA="1"))
        self.assertEqual(d, ["input differs"])

    def test_rejects_wrong_version(self):
        d = self.mutated("calls-basic", lambda r: r.update(v=1))
        self.assertEqual(d, ["observed invalid: v is not 0"])

    def test_rejects_forged_native_claim(self):
        rec = copy.deepcopy(self.records["calls-basic"])
        rec["capture"].update(native_status="native", kind="native-reference")
        rec["capture"]["host"] = {"os": "linux", "arch": "aarch64"}
        errs = h.validate(rec)
        self.assertIn("native claimed without a Darwin arm64 host", errs)
        rec["capture"]["host"] = {"os": "darwin", "arch": "arm64", "translated": "1",
                                  "product_version": "x", "build_version": "y"}
        self.assertIn("native claimed without a Darwin arm64 host", h.validate(rec))
        rec["capture"]["host"] = {"os": "darwin", "arch": "arm64", "translated": "0"}
        self.assertIn("native record lacks host product_version", h.validate(rec))

    def test_rejects_uppercase_hex(self):
        rec = copy.deepcopy(self.records["calls-basic"])
        rec["outcome"]["stderr_hex"] = rec["outcome"]["stderr_hex"].upper()
        self.assertIn("stderr_hex is not lower-case hex", h.validate(rec))

    def test_real_wrong_behaviour_is_caught(self):
        """A real probe run with a changed input, not a hand-edited record, must diverge."""
        case = copy.deepcopy(self.cases["io-argv-env-stdin"])
        case["stdin_hex"] = case["stdin_hex"][:-2] + "0b"
        probe = self.built["io"]
        outcome, raw, pids = h.execute(probe["path"], case)
        rec = h.make_record(case, probe, outcome, raw, pids, h.host_info(), h.compiler_version("cc"))
        rec["input"] = self.records["io-argv-env-stdin"]["input"]  # pretend the input was the same
        d = h.compare(self.records["io-argv-env-stdin"], rec)
        self.assertEqual(len(d), 1)
        self.assertTrue(d[0].startswith("stdout differs at byte"))


class Units(unittest.TestCase):
    def test_pid_normalization_keeps_relationships(self):
        s = {"stdout": b"[pid 10] [pid 11] [pid 12] [pid 11] 12 pid 13", "stderr": b"[pid 12][pid 14]"}
        out, labels = h.normalize_pids(s, {"self": 11, "runner": 10})
        self.assertEqual(out["stdout"], b"[pid RUNNER] [pid SELF] [pid P1] [pid SELF] 12 pid 13")
        self.assertEqual(out["stderr"], b"[pid P1][pid P2]")
        self.assertEqual(labels, {"10": "RUNNER", "11": "SELF", "12": "P1", "14": "P2"})

    def test_distinct_pids_never_merge(self):
        a, _ = h.normalize_pids({"stdout": b"[pid 5][pid 6]", "stderr": b""}, {"self": 1, "runner": 2})
        b, _ = h.normalize_pids({"stdout": b"[pid 5][pid 5]", "stderr": b""}, {"self": 1, "runner": 2})
        self.assertNotEqual(a["stdout"], b["stdout"])

    def test_unsafe_fixture_paths(self):
        for bad in ("/etc/passwd", "../x", "a/../../b", ""):
            with self.assertRaises(h.HarnessError):
                h.safe_rel(bad)

    def test_cases_reject_implicit_argv(self):
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            json.dump({"v": 0, "cases": [{"id": "x", "probe": "io", "argv": [], "stdin_hex": "",
                                          "env": {}, "fixtures": [], "timeout_s": 1}]}, f)
        try:
            with self.assertRaises(h.HarnessError):
                h.load_cases(f.name)
        finally:
            Path(f.name).unlink()

    def test_native_status(self):
        self.assertEqual(h.native_status({"os": "darwin", "arch": "arm64", "translated": "0"}), "native")
        self.assertEqual(h.native_status({"os": "darwin", "arch": "x86_64"}), "pending")
        self.assertEqual(h.native_status({"os": "linux", "arch": "arm64"}), "pending")


if __name__ == "__main__":
    unittest.main()
