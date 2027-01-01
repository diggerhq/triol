"""Host tests for the T0 runner: recorded vectors, generated mutations, replay, harness faults."""
import json
import os
from pathlib import Path
import random
import sys
import tempfile
import unittest

from qa.runner import t0

HERE = Path(__file__).resolve().parent
MOCK = HERE / "mock_guest.py"
VECTORS = json.loads((HERE / "vectors/t0_cases.json").read_text())
RECORDS = sorted((HERE / "vectors/records").glob("*.json"))
SEED = bytes(range(32))
STALE = "00112233445566778899aabbccddeeff"


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        self.n = 0

    def tearDown(self):
        self.tmp.cleanup()

    def live(self, steps, chunk=0, timeout=1.5, **kw):
        self.n += 1
        script = self.dir / f"s{self.n}.json"
        script.write_text(json.dumps(steps))
        out = self.dir / f"r{self.n}.json"
        cmd = [sys.executable, "-I", str(MOCK), str(script), "{challenge}", str(chunk)]
        kw.setdefault("stale", [STALE])
        record = t0.run(cmd, out, timeout=timeout, seed=kw.pop("seed", SEED), **kw)
        self.assertEqual(json.loads(out.read_text()), record)
        return record

    def assertReplays(self, record):
        result, problems = t0.replay(json.loads(json.dumps(record)))
        self.assertEqual(problems, [])
        self.assertEqual(result, record["verdict"])


class RecordedVectors(Base):
    def test_every_vector_live_and_replayed(self):
        for case in VECTORS["cases"]:
            with self.subTest(case["name"]):
                record = self.live(case["steps"], case["chunk"])
                got = record["verdict"]
                self.assertEqual((got["class"], got["reason"]),
                                 (case["expect"]["class"], case["expect"]["reason"]), got)
                self.assertReplays(record)

    def test_committed_records_replay(self):
        self.assertTrue(RECORDS, "no committed records")
        for path in RECORDS:
            with self.subTest(path.name):
                result, problems = t0.replay(json.loads(path.read_text()))
                self.assertEqual(problems, [])


class Generated(Base):
    """Random fragmentations of the success stream pass; every single-line mutation fails."""

    def ok_lines(self, challenge):
        return [line.replace("CHALLENGE", challenge.hex()) for line in t0.G1_SUCCESS]

    def judge_chunks(self, data, seed, challenge, rng):
        judge = t0.Judge(challenge, t0.G1_SUCCESS)
        i = 0
        while i < len(data):
            n = rng.randint(1, 40)
            if judge.feed("serial", data[i:i + n]):
                break
            i += n
        return judge.finish("eof")

    def test_fragmentation_passes(self):
        rng = random.Random(1)
        for k in range(200):
            seed = rng.randbytes(32)
            ch = t0.derive_challenge(seed)
            nl = "\r\n" if k % 2 else "\n"
            data = (nl.join(self.ok_lines(ch)) + nl).encode()
            self.assertEqual(self.judge_chunks(data, seed, ch, rng)["class"], t0.PASS)

    def test_mutations_fail(self):
        rng = random.Random(2)
        ch = t0.derive_challenge(SEED)
        lines = self.ok_lines(ch)
        mutants = []
        for i in range(len(lines)):
            mutants.append(lines[:i] + lines[i + 1:])              # drop
            mutants.append(lines[:i + 1] + lines[i:])              # duplicate
            for _ in range(5):                                     # corrupt one byte
                line = bytearray(lines[i].encode())
                j = rng.randrange(len(line))
                line[j] = rng.choice([c for c in b" 0123456789abcdefTZ\t" if c != line[j]])
                mutants.append(lines[:i] + [line.decode()] + lines[i + 1:])
            for j in range(i + 1, len(lines)):                     # swap
                m = list(lines)
                m[i], m[j] = m[j], m[i]
                if m != lines:
                    mutants.append(m)
        for m in mutants:
            data = ("\n".join(m) + "\n").encode()
            with self.subTest(m=m):
                got = self.judge_chunks(data, SEED, ch, rng)
                self.assertEqual(got["status"], "fail")
                self.assertNotEqual(got["class"], t0.HARNESS)

    def test_serial_total_limit(self):
        ch = t0.derive_challenge(SEED)
        judge = t0.Judge(ch, t0.G1_SUCCESS, limits={"serial_bytes": 100})
        self.assertEqual(judge.feed("serial", ("\n".join(self.ok_lines(ch)) + "\n").encode())
                         ["reason"], "excessive_output")

    def test_other_run_challenge_is_rejected(self):
        """A transcript that passed for one seed fails for every other fresh challenge."""
        ch = t0.derive_challenge(SEED)
        data = ("\n".join(self.ok_lines(ch)) + "\n").encode()
        other = t0.derive_challenge(bytes(32))
        judge = t0.Judge(other, t0.G1_SUCCESS, stale=[ch])
        judge.feed("serial", data)
        self.assertEqual(judge.finish("eof")["reason"], "stale_challenge")


class Harness(Base):
    def test_launch_error_is_harness_failure(self):
        out = self.dir / "r.json"
        rec = t0.run([str(self.dir / "missing-binary"), "{challenge}"], out, timeout=1, seed=SEED)
        self.assertEqual((rec["verdict"]["class"], rec["verdict"]["reason"]),
                         (t0.HARNESS, "launch_error"))
        self.assertReplays(rec)

    def test_missing_board_is_profile_error(self):
        fake = self.dir / "qemu"
        fake.write_text("#!/bin/sh\n[ \"$1\" = --version ] && echo 'QEMU emulator version 7.2'\n"
                        "[ \"$2\" = help ] && printf 'virt-7.2  QEMU 7.2 ARM Virtual Machine\\n'\n"
                        "exit 1\n")
        fake.chmod(0o755)
        out = self.dir / "r.json"
        rec = t0.run([str(fake), "{challenge}"], out, timeout=1, seed=SEED,
                     preflight=t0.qemu_preflight(str(fake), "virt-8.2"))
        self.assertEqual((rec["verdict"]["class"], rec["verdict"]["reason"]),
                         (t0.HARNESS, "profile_error"))
        self.assertReplays(rec)
        ok = t0.qemu_preflight(str(fake), "virt-7.2")()
        self.assertIsNone(ok)

    def test_stale_record_not_overwritten(self):
        out = self.dir / "r.json"
        out.write_text("old")
        with self.assertRaises(t0.HarnessError):
            t0.run([sys.executable, "-c", "pass", "{challenge}"], out, timeout=1)
        self.assertEqual(out.read_text(), "old")

    def test_command_must_take_challenge(self):
        with self.assertRaises(ValueError):
            t0.run([sys.executable, "-c", "pass"], self.dir / "r.json", timeout=1)

    def test_bad_timeout(self):
        for limit in (0, -1, float("nan"), float("inf")):
            with self.assertRaises(ValueError):
                t0.run([sys.executable, "{challenge}"], self.dir / "r.json", timeout=limit)

    def test_fresh_challenge_each_run_and_file_removed(self):
        steps = [{"serial": "T0 BOOT 14\n"}]
        a = self.live(steps, seed=None)
        b = self.live(steps, seed=None)
        self.assertNotEqual(a["challenge"], b["challenge"])
        self.assertEqual(t0.derive_challenge(bytes.fromhex(a["seed"])).hex(), a["challenge"])
        path = Path(next(x for x in a["command"] if x.endswith("challenge.bin")))
        self.assertFalse(path.exists())

    def test_process_code_is_not_guest_status(self):
        rec = self.live([{"serial": "".join(
            line.replace("CHALLENGE", "{CHALLENGE}") + "\n" for line in t0.G1_SUCCESS)},
            {"exit": 3}])
        self.assertEqual(rec["verdict"]["class"], t0.PASS)
        self.assertIn(rec["after_end"], ("guest_exit", "host_stop"))

    def test_host_stop_recorded_after_end(self):
        rec = self.live([{"serial": "".join(
            line.replace("CHALLENGE", "{CHALLENGE}") + "\n" for line in t0.G1_SUCCESS)},
            {"sleep": 5}])
        self.assertEqual((rec["verdict"]["class"], rec["after_end"]), (t0.PASS, "host_stop"))


class ReplayTamper(Base):
    def setUp(self):
        super().setUp()
        self.rec = self.live([{"serial": "".join(
            line.replace("CHALLENGE", "{CHALLENGE}") + "\n" for line in t0.G1_SUCCESS)}])
        self.assertEqual(self.rec["verdict"]["class"], t0.PASS)

    def tampered(self, fn):
        rec = json.loads(json.dumps(self.rec))
        fn(rec)
        return t0.replay(rec)[1]

    def test_changed_verdict(self):
        self.assertTrue(self.tampered(lambda r: r["verdict"].update({"class": t0.GUEST})))

    def test_changed_challenge(self):
        self.assertTrue(self.tampered(lambda r: r.update({"challenge": STALE})))

    def test_changed_transcript(self):
        def edit(r):
            r["events"][0][2] = r["events"][0][2].replace("3337", "3336")  # "37" -> "36"
        self.assertTrue(self.tampered(edit))

    def test_wrong_version(self):
        self.assertTrue(self.tampered(lambda r: r.update({"v": 1})))


class BootRunnerUnchanged(unittest.TestCase):
    def test_boot_api_is_still_there(self):
        from qa.runner.boot import BootError, observe, run_boot  # noqa: F401
        self.assertTrue(callable(run_boot) and callable(observe))


if __name__ == "__main__":
    unittest.main()
