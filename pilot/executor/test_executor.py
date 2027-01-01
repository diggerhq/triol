#!/usr/bin/env python3
"""P02 QEMU scenarios. Needs P02_GUEST (the F09 guest ELF) and P02_FIXTURES (fixtures.py
output). Writes per-case results to $P02_EVIDENCE/results.json when set.

Every non-success case asserts the exact verdict and that nothing was extracted as a
successful artifact; every case asserts teardown left only the shared read-only base.
"""
import json
import os
import re
import secrets
import shutil
import signal
import sys
import tempfile
import threading
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import executor as E  # noqa: E402

REPO = E.REPO
GUEST = os.environ.get("P02_GUEST", os.path.join(REPO, "build/f09/aarch64-unknown-none-softfloat/release/tirol-virtio"))
FIX = os.environ.get("P02_FIXTURES", os.path.join(REPO, "build/p02-fixtures"))
BASE = os.path.join(REPO, "drivers/virtio/vectors/base")
RESULTS = {}
CANARY = "tirol-p02-canary-" + secrets.token_hex(12)


def pattern(n):
    return bytes((i * 31 + 7) & 0xFF for i in range(n))


def record(name, res):
    RESULTS[name] = {k: res.get(k) for k in ("verdict", "reasons", "exit_status", "artifacts", "dropped",
                                              "seconds", "serial_bytes", "output_bytes", "nonce",
                                              "input_sha256", "teardown", "serial_devices")}
    iso = res.get("isolation")
    if iso:
        RESULTS[name]["isolation"] = {"sockets": iso["sockets"], "images_open": iso["images_open"],
                                      "writable_files": [os.path.basename(p) for p in iso["writable_files"]],
                                      "env_names": sorted(e.split("=", 1)[0] for e in iso["env"])}


class Base(unittest.TestCase):
    guest = GUEST

    @classmethod
    def setUpClass(cls):
        os.environ["TIROL_P02_SECRET"] = CANARY  # present in the host process only
        cls.ex = E.Executor(cls.guest, BASE)
        cls.tmp = tempfile.mkdtemp(prefix="p02-test-")

    @classmethod
    def tearDownClass(cls):
        cls.ex.close()
        shutil.rmtree(cls.tmp, ignore_errors=True)

    def ws(self, files):
        d = tempfile.mkdtemp(dir=self.tmp)
        for n, v in files.items():
            with open(os.path.join(d, n), "wb") as f:
                f.write(v if isinstance(v, bytes) else v.encode())
        return d

    def run_job(self, name, lines, files=None, artifacts=(), **lim):
        spec = E.JobSpec(self.ws(files or {}), ["f9-script", *lines], list(artifacts),
                         E.Limits(**{"timeout_s": 60, **lim}))
        res = self.ex.run(spec)
        record(name, res)
        self.clean(res)
        return res

    def clean(self, res):
        iso = res.get("isolation")
        if iso:  # in every job: QEMU never holds a socket or any writable file but its scratch
            self.assertEqual(iso["sockets"], 0)
            self.assertLessEqual(set(iso["writable_files"]), {os.path.join(res["jobdir"], "scratch.img")})
        self.assertTrue(res["teardown"]["jobdir_removed"])
        self.assertFalse(os.path.exists(res["jobdir"]))
        self.assertEqual(res["teardown"]["root_after"], ["base.img"])

    def failed(self, res, verdict):
        self.assertEqual(res["verdict"], verdict, res["reasons"])
        self.assertNotEqual(res["verdict"], "success")
        if verdict != "job_failed":
            self.assertEqual(res["artifacts"], {})


class Jobs(Base):
    def test_01_success(self):
        res = self.run_job("success", ["log start", "upper in:greeting.txt out.txt",
                                        "copy base:words.txt words.txt", "fill 3000 pat.bin", "exit 0"],
                           {"greeting.txt": "hello p02\n"}, artifacts=["out.txt", "pat.bin"])
        self.assertEqual(res["verdict"], "success", res["reasons"])
        files = res["_artifact_bytes"]
        self.assertEqual(files, {"out.txt": b"HELLO P02\n", "pat.bin": pattern(3000)})
        self.assertEqual(res["dropped"], ["words.txt"])  # produced but not approved
        self.assertEqual(res["logs"], ["start"])

    def test_02_failed_job(self):
        res = self.run_job("job-failed", ["copy in:a.txt a.txt", "exit 3"], {"a.txt": "a"}, artifacts=["a.txt"])
        self.failed(res, "job_failed")
        self.assertEqual(res["exit_status"], 3)

    def test_03_guest_crash(self):
        res = self.run_job("guest-crash", ["log partial", "crash"])
        self.failed(res, "guest_crash")
        self.assertTrue(any("no terminator" in r for r in res["reasons"]), res["reasons"])

    def test_04_script_abort(self):
        res = self.run_job("script-abort", ["log partial", "copy in:absent.txt x.txt", "exit 0"])
        self.failed(res, "guest_crash")

    def test_05_vmm_killed(self):
        spec = E.JobSpec(self.ws({}), ["f9-script", "fill 400000 big.bin", "exit 0"], ["big.bin"],
                         E.Limits(timeout_s=60, scratch_sectors=4096, max_output_bytes=1 << 21,
                                  max_artifact_bytes=1 << 21))
        res = self.ex.run(spec, on_start=lambda j, p: os.killpg(p.pid, signal.SIGKILL))
        record("vmm-killed", res)
        self.clean(res)
        self.failed(res, "guest_crash")

    def test_06_disk_full(self):
        res = self.run_job("disk-full", ["fill 2000 one.bin", "fill 9000 two.bin", "exit 0"],
                           artifacts=["one.bin", "two.bin"], scratch_sectors=16)
        self.failed(res, "disk_full")

    def test_07_oversized_output(self):
        res = self.run_job("oversized-output", ["fill 20000 big.bin", "exit 0"], artifacts=["big.bin"],
                           scratch_sectors=256, max_output_bytes=8192)
        self.failed(res, "output_too_large")

    def test_08_oversized_artifact(self):
        res = self.run_job("oversized-artifact", ["fill 5000 a.bin", "exit 0"], artifacts=["a.bin"],
                           max_artifact_bytes=4096)
        self.failed(res, "output_too_large")

    def test_09_next_job_starts_clean(self):
        marker = "only-job-a-" + secrets.token_hex(8)
        a = self.run_job("clean-a", ["copy in:m.txt m.txt", "exit 0"], {"m.txt": marker}, artifacts=["m.txt"])
        self.assertEqual(a["verdict"], "success", a["reasons"])
        b = self.run_job("clean-b", ["copy in:n.txt n.txt", "exit 0"], {"n.txt": "job b\n"},
                         artifacts=["m.txt", "n.txt"])
        self.assertEqual(b["verdict"], "success", b["reasons"])
        self.assertEqual(b["_artifact_bytes"], {"n.txt": b"job b\n"})
        self.assertEqual(b["missing"], ["m.txt"])
        self.assertNotEqual(a["nonce"], b["nonce"])
        self.assertNotEqual(a["jobdir"], b["jobdir"])
        seen = json.dumps(b, default=repr)
        self.assertNotIn(marker, seen)
        self.assertNotIn(a["nonce"], seen)

    def test_10_isolation(self):
        # Long enough (about a second of TCG) that the live process is sampled many times.
        res = self.run_job("isolation", ["log isolation", "fill 900000 pad.bin", "exit 0"],
                           scratch_sectors=4096, max_output_bytes=1 << 21, max_artifact_bytes=1 << 21)
        self.assertEqual(res["verdict"], "success", res["reasons"])
        iso = res["isolation"]
        self.assertIsNotNone(iso, "could not inspect the live QEMU process")
        # Secret: not in QEMU's environment, nor anywhere in what came back.
        self.assertFalse([e for e in iso["env"] if CANARY in e or e.startswith("TIROL_P02_SECRET")])
        self.assertNotIn(CANARY, json.dumps(res, default=str))
        # Network: no NIC requested, no sockets held, guest sees only the three block devices.
        argv = res["qemu_argv"]
        self.assertIn("-nodefaults", argv)
        self.assertEqual(argv[argv.index("-nic") + 1], "none")
        self.assertEqual(iso["sockets"], 0)
        self.assertEqual(res["serial_devices"], ["base ro=1", "input ro=1", "scratch ro=0"])
        # Writable host mount: the only writable file QEMU holds is this job's scratch image.
        self.assertEqual(iso["writable_files"], [os.path.join(res["jobdir"], "scratch.img")])
        self.assertEqual(iso["images_open"], ["base.img", "input.img", "scratch.img"])
        self.assertEqual(argv[argv.index("-sandbox") + 1], E.SANDBOX)

    def test_11_concurrent_jobs_share_nothing(self):
        out = {}

        def go(k):
            spec = E.JobSpec(self.ws({"x.txt": k * 50}), ["f9-script", "copy in:x.txt x.txt", "exit 0"],
                             ["x.txt"], E.Limits(timeout_s=60))
            out[k] = self.ex.run(spec)
        ts = [threading.Thread(target=go, args=(k,)) for k in "pq"]
        [t.start() for t in ts]
        [t.join() for t in ts]
        record("concurrent-p", out["p"])
        record("concurrent-q", out["q"])
        for k in "pq":
            self.assertEqual(out[k]["verdict"], "success", out[k]["reasons"])
            self.assertEqual(out[k]["_artifact_bytes"], {"x.txt": (k * 50).encode()})
            self.assertFalse(os.path.exists(out[k]["jobdir"]))
        self.assertNotEqual(out["p"]["nonce"], out["q"]["nonce"])
        self.assertEqual(sorted(os.listdir(self.ex.root)), ["base.img"])

    def test_12_staging_reproducible(self):
        files = {"b.txt": "bee", "a.txt": "ay"}
        r1 = self.run_job("stage-1", ["exit 0"], files)
        r2 = self.run_job("stage-2", ["exit 0"], dict(reversed(list(files.items()))))
        self.assertEqual(r1["input_sha256"], r2["input_sha256"])

    def test_13_workspace_refused(self):
        d = self.ws({"job": "exit 0\n"})
        res = self.ex.run(E.JobSpec(d, ["f9-script", "exit 0"]))
        self.failed(res, "infra_error")
        d = self.ws({"a.txt": "a"})
        os.symlink("/etc/hostname", os.path.join(d, "link.txt"))
        res = self.ex.run(E.JobSpec(d, ["f9-script", "exit 0"]))
        self.failed(res, "infra_error")
        self.clean(res)
        res = self.ex.run(E.JobSpec(self.ws({}), ["/bin/sh", "-c", "true"]))
        self.failed(res, "infra_error")  # real argv needs C06 (stub)
        self.clean(res)


class Hostile(Base):
    """Guests that lie, hang or flood."""
    guest = os.path.join(FIX, "forge.elf")

    def test_20_forged_serial_is_not_success(self):
        res = self.run_job("forged-serial", ["exit 0"])
        self.failed(res, "guest_crash")
        self.assertIn("F9 JOB END status=0", res["serial"])  # it did lie


class Hang(Base):
    guest = os.path.join(FIX, "hang.elf")

    def test_30_timeout(self):
        res = self.run_job("timeout", ["exit 0"], timeout_s=3)
        self.failed(res, "timeout")
        self.assertLess(res["seconds"], 10)

    def test_31_cancel(self):
        spec = E.JobSpec(self.ws({}), ["f9-script", "exit 0"], [], E.Limits(timeout_s=60))
        threading.Timer(1.0, lambda: [self.ex.cancel(j) for j in self.ex.live_jobs()]).start()
        res = self.ex.run(spec)
        record("cancel", res)
        self.clean(res)
        self.failed(res, "cancelled")
        self.assertLess(res["seconds"], 10)
        self.assertEqual(self.ex.live_jobs(), [])


class Flood(Base):
    guest = os.path.join(FIX, "flood.elf")

    def test_40_serial_flood(self):
        res = self.run_job("serial-flood", ["exit 0"], timeout_s=30, max_serial_bytes=16384)
        self.failed(res, "output_too_large")
        self.assertLessEqual(len(res["serial"]), 16384)


class Guard(unittest.TestCase):
    def test_50_argv_guard(self):
        jd, base, k = "/tmp/p02-j9p", "/tmp/p02-b/base.img", "/tmp/k.elf"
        ok = E.qemu_argv("qemu", k, [(base, True), (jd + "/input.img", True), (jd + "/scratch.img", False)], 256)
        E.guard_argv(ok, jd, base, k)
        bad = [
            E.qemu_argv("qemu", k, [(base, False), (jd + "/input.img", True), (jd + "/scratch.img", False)], 256),
            E.qemu_argv("qemu", k, [(base, True), (jd + "/input.img", True), ("/home/x.img", False)], 256),
            E.qemu_argv("qemu", k, [(base, True), (jd + "/input.img", False), (jd + "/scratch.img", False)], 256),
            E.qemu_argv("qemu", k, [(base, True), (jd + "/input.img", True), (jd + "/scratch.img", False),
                                    ("/tmp/other/scratch.img", False)], 256),
            E.qemu_argv("qemu", "/tmp/other.elf", [(base, True), (jd + "/input.img", True), (jd + "/scratch.img", False)], 256),
            [x.replace(E.SANDBOX, "off") for x in ok],
            ok + ["-device", "virtio-net-device"],
            ok + ["-device", "virtio-blk-device,drive=d9"],
            ok + ["-virtfs", "local,path=/"],
            ok + ["-netdev", "user,id=n"],
            ok[:ok.index("-nic")] + ["-nic", "user"] + ok[ok.index("-nic") + 2:],
            ok + ["-chardev", "socket,id=c,path=/tmp/s"],
            ok + ["-qmp", "tcp:127.0.0.1:4444"],
        ]
        for a in bad:
            with self.assertRaises(E.Refused, msg=" ".join(a)):
                E.guard_argv(a, jd, base, k)


class Cli(Base):
    def cli(self, req, out):
        rp = os.path.join(self.tmp, "req.json")
        with open(rp, "w") as f:
            json.dump(req, f)
        return __import__("subprocess").run([sys.executable, "-I", os.path.join(HERE, "executor.py"), "run",
                                             "--request", rp, "--out", out], capture_output=True, text=True,
                                            timeout=120)

    def test_60_request_success(self):
        out = os.path.join(self.tmp, "cli-ok")
        p = self.cli({"v": 0, "guest": GUEST, "workspace": self.ws({"a.txt": "abc"}),
                      "argv": ["f9-script", "upper in:a.txt a.txt", "exit 0"], "artifacts": ["a.txt"],
                      "limits": {"timeout_s": 60}}, out)
        self.assertEqual(p.returncode, 0, p.stderr)
        with open(os.path.join(out, "result.json")) as f:
            r = json.load(f)
        self.assertEqual(r["verdict"], "success")
        with open(os.path.join(out, "artifacts", "a.txt"), "rb") as f:
            self.assertEqual(f.read(), b"ABC")

    def test_61_request_real_argv_blocked(self):
        # P03 shape: stage argvs of the P01 build. Needs C06; must not produce a result.json.
        out = os.path.join(self.tmp, "cli-p03")
        p = self.cli({"v": 0, "job": "p01-zlib-1.3.1-static", "variant": "pass", "condition": "cold",
                      "argv": [["/bin/sh", "./configure", "--static"], ["make", "-j1"]],
                      "artifacts": ["libz.a"], "network": "deny", "out": out}, out)
        self.assertEqual(p.returncode, E.BLOCKED, p.stderr)
        self.assertIn("blocked", p.stderr)
        self.assertFalse(os.path.exists(os.path.join(out, "result.json")))


def tearDownModule():
    out = os.environ.get("P02_EVIDENCE")
    if out:
        os.makedirs(out, exist_ok=True)
        with open(os.path.join(out, "results.json"), "w") as f:
            json.dump({"cases": RESULTS, "mutate": sorted(E.MUTATE)}, f, indent=1, sort_keys=True, default=str)
            f.write("\n")


if __name__ == "__main__":
    unittest.main(verbosity=2)
