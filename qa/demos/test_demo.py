"""E07 tests. Host-only by default (mock guest, test configuration); the QEMU class runs when
E07_G1_ELF (B06) or E07_V01_ELF (V01) names a kernel ELF and qemu-system-aarch64 is on PATH (check.sh --qemu)."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

from qa.demos import demo

ROOT = Path(__file__).resolve().parents[2]
MOCK = ROOT / "qa" / "runner" / "mock_guest.py"
G1_SCRIPT = [{"serial": "T0 BOOT 14\nT0 START 1\nT0 DATA 1 1 {CHALLENGE}\nT0 EXIT 1 37\nT0 START 2\n"
                        "T0 FAULT 2 GUARD\nT0 START 3\nT0 DATA 3 1 {CHALLENGE}\nT0 EXIT 3 37\nT0 CLEAN 0 0\nT0 END\n"},
             {"exit": 0}]


class Base(unittest.TestCase):
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp(prefix="e07-test-"))
        self.ledger = self.dir / "ledger.jsonl"
        self.script = self.dir / "g1.json"
        self.script.write_text(json.dumps(G1_SCRIPT))

    def tearDown(self):
        shutil.rmtree(self.dir, ignore_errors=True)

    def g1(self, name, ticket=None, script=None):
        ticket = ticket or demo.issue(self.ledger, 2, "test-evaluator")
        cmd = [sys.executable, "-I", str(MOCK), str(script or self.script), "{challenge}", "7"]
        m, record = demo.capture(self.ledger, ticket, self.dir / name, command=cmd, timeout=10)
        return ticket, m, record

    def reason(self, bundle, ticket=None, grade=None):
        return demo.verify(self.dir / bundle, demo.read_ledger(self.ledger), ticket=ticket, grade=grade)["reason"]


class Positive(Base):
    def test_g1_cast_bound_accepted_and_listed_with_grade(self):
        ticket, m, record = self.g1("b")
        self.assertEqual(record["verdict"]["class"], "pass")
        self.assertEqual(demo.read_ledger(self.ledger)[0]["challenge"], record["challenge"])
        cast = (self.dir / "b" / "demo.cast").read_text().splitlines()
        header = json.loads(cast[0])
        self.assertEqual((header["version"], header["tirol"]["challenge"]), (2, record["challenge"]))
        self.assertIn(f"T0 DATA 1 1 {record['challenge']}", "".join(json.loads(x)[2] for x in cast[1:]))
        entry, r = demo.accept(self.dir / "b", self.ledger, ticket, "pass", "test-evaluator", "ok")
        self.assertEqual((entry["op"], r["challenge_echoed"]), ("accept", True))
        rows = demo.write_index(self.ledger)
        self.assertEqual([(x["status"], x["grade"], x["a08"]) for x in rows], [("accepted", "pass", "pass pass")])
        page = (self.dir / "INDEX.md").read_text()
        self.assertIn(f"| 2 | {ticket} | accepted | pass | `pass pass` | yes | [cast](b/demo.cast)", page)
        self.assertIn(f"[{ticket}](#{ticket}) | pass |", page)

    def test_cast_is_a_pure_function_of_the_record(self):
        ticket, m, record = self.g1("b")
        self.assertEqual(demo.make_cast(record, 2, ticket), (self.dir / "b" / "demo.cast").read_bytes())

    def test_png_round_trip(self):
        rgb = bytes(range(256)) * 9  # 24x32 RGB
        w, h, back = demo.png_decode(demo.png_encode(24, 32, rgb[:24 * 32 * 3]))
        self.assertEqual((w, h, back), (24, 32, rgb[:24 * 32 * 3]))


class Negative(Base):
    def test_replayed_recording_from_earlier_run_is_rejected_and_listed(self):
        """Ticket negative control: an earlier run's capture fails the challenge check."""
        t1, _, _ = self.g1("first")
        self.assertEqual(demo.accept(self.dir / "first", self.ledger, t1, "pass", "ev")[0]["op"], "accept")
        t2 = demo.issue(self.ledger, 2, "ev")  # the next grading round
        entry, _ = demo.accept(self.dir / "first", self.ledger, t2, "pass", "ev")
        self.assertEqual((entry["op"], entry["reason"]), ("reject", "stale_challenge"))
        shutil.copytree(self.dir / "first", self.dir / "copy")  # byte-identical resubmission
        entry, _ = demo.accept(self.dir / "copy", self.ledger, t1, "pass", "ev")
        self.assertEqual((entry["op"], entry["reason"]), ("reject", "stale_challenge"))
        rows = demo.write_index(self.ledger)
        self.assertEqual([(x["status"], x["reason"]) for x in rows],
                         [("accepted", ""), ("rejected", "stale_challenge"), ("rejected", "stale_challenge")])
        self.assertIn(f"| 2 | {t2} (ran under {t1}) | rejected `stale_challenge` |", (self.dir / "INDEX.md").read_text())

    def test_capture_moved_to_a_fresh_ticket_fails_the_challenge(self):
        t1, _, _ = self.g1("b")
        t2 = demo.issue(self.ledger, 2, "ev")
        m = json.loads((self.dir / "b" / "bundle.json").read_text())
        m["ticket"] = t2
        (self.dir / "b" / "bundle.json").write_text(json.dumps(m))
        self.assertEqual(self.reason("b", t2), "wrong_challenge")

    def test_tampering_is_rejected(self):
        t, _, _ = self.g1("b")
        for name, edit, want in (
                ("demo.cast", lambda s: s.replace("T0 EXIT 1 37", "T0 EXIT 1 38"), "tampered_cast"),
                ("transcript.txt", lambda s: s + "extra\n", "tampered_cast"),
                ("run.json", lambda s: s.replace('"elapsed_s": ', '"elapsed_s": 1'), "tampered_record")):
            shutil.copytree(self.dir / "b", self.dir / name)
            p = self.dir / name / name
            p.write_text(edit(p.read_text()))
            self.assertEqual(self.reason(name, t), want, name)

    def test_record_rewritten_consistently_still_fails_replay(self):
        t, _, _ = self.g1("b")
        rec = json.loads((self.dir / "b" / "run.json").read_text())
        rec["verdict"] = dict(rec["verdict"], reason="other")
        raw = json.dumps(rec).encode()
        (self.dir / "b" / "run.json").write_bytes(raw)
        m = json.loads((self.dir / "b" / "bundle.json").read_text())
        m["record_sha256"] = __import__("hashlib").sha256(raw).hexdigest()
        (self.dir / "b" / "bundle.json").write_text(json.dumps(m))
        self.assertEqual(self.reason("b", t), "record_not_reproduced")

    def test_changed_after_acceptance_is_listed_as_rejected(self):
        t, _, _ = self.g1("b")
        demo.accept(self.dir / "b", self.ledger, t, "pass", "ev")
        p = self.dir / "b" / "demo.cast"
        p.write_text(p.read_text() + "[9.9, \"o\", \"forged\"]\n")
        self.assertEqual([(x["status"], x["reason"]) for x in demo.write_index(self.ledger)],
                         [("rejected", "tampered_cast")])

    def test_unknown_ticket_and_rung_mismatch(self):
        t, _, _ = self.g1("b")
        self.assertEqual(demo.verify(self.dir / "b", [])["reason"], "unknown_ticket")
        led = demo.read_ledger(self.ledger)
        led[0] = dict(led[0], rung=4)
        self.assertEqual(demo.verify(self.dir / "b", led)["reason"], "wrong_rung")

    def test_capture_guards(self):
        t, _, _ = self.g1("b")
        with self.assertRaises(FileExistsError):
            self.g1("b")
        demo.accept(self.dir / "b", self.ledger, t, "pass", "ev")
        with self.assertRaisesRegex(ValueError, "already consumed"):
            self.g1("c", ticket=t)
        t4 = demo.issue(self.ledger, 4, "ev")
        with self.assertRaisesRegex(ValueError, "no T0 transcript yet"):
            demo.capture(self.ledger, t4, self.dir / "d", command=["x", "{challenge}"])
        nochal = self.dir / "nochal.json"
        nochal.write_text('["T0 BOOT 14", "T0 END"]')
        with self.assertRaisesRegex(ValueError, "never echoes CHALLENGE"):
            demo.capture(self.ledger, t4, self.dir / "e", command=["x", "{challenge}"], expect_file=nochal)
        t1 = demo.issue(self.ledger, 1, "ev")
        with self.assertRaisesRegex(ValueError, "needs screenshots"):
            demo.capture(self.ledger, t1, self.dir / "f", command=["x", "{challenge}"],
                         expect_file=ROOT / "qa/demos/expect/boot-screen-proposed.json")

    def test_guest_echoing_the_wrong_challenge_fails_a08(self):
        bad = self.dir / "bad.json"
        bad.write_text(json.dumps([{"serial": G1_SCRIPT[0]["serial"].replace("{CHALLENGE}", "{STALE}")}]))
        t, _, record = self.g1("b", script=bad)
        self.assertEqual(record["verdict"]["reason"], "wrong_challenge")
        self.assertEqual(demo.verify(self.dir / "b", demo.read_ledger(self.ledger), ticket=t, grade="pending")["reason"],
                         "unbound_challenge")
        entry, r = demo.accept(self.dir / "b", self.ledger, t, "fail", "ev")
        self.assertEqual((entry["op"], r["challenge_echoed"]), ("accept", False))


class Tap(unittest.TestCase):
    def test_serial_passes_through_unchanged_without_checkpoints(self):
        data = b"EL0Q A\nEL0", b"Q B partial", b" line\nT0 EN", b"D-not\nT0 END\ntail"
        prog = "import os,sys,time\nfor c in %r:\n    os.write(1,c); time.sleep(0.05)\nos.write(2,b'err1\\nerr2')" % (data,)
        out = subprocess.run([sys.executable, "-I", str(ROOT / "qa/demos/tap.py"), "--qmp", "/nonexistent",
                              "--dir", "/tmp", "--at", "NEVER", "--", sys.executable, "-c", prog],
                             capture_output=True, timeout=20)
        self.assertEqual((out.returncode, out.stdout, out.stderr), (0, b"".join(data), b"err1\nerr2\n"))


QEMU = shutil.which("qemu-system-aarch64")


@unittest.skipUnless(os.environ.get("E07_G1_ELF") and QEMU, "needs E07_G1_ELF (B06 kernel) and QEMU")
class QemuG1(Base):
    """Real QEMU virt TCG run of B06's kernel (integration/raw): the G1 rung, bound and replayed."""

    def test_b06_g1_cast_bound_then_replay_rejected(self):
        t = demo.issue(self.ledger, 2, "ev")
        m, record = demo.capture(self.ledger, t, self.dir / "g", qemu=Path(os.environ["E07_G1_ELF"]),
                                 input_addr=0x41000000, timeout=60)
        self.assertEqual(record["verdict"]["class"], "pass")
        entry, r = demo.accept(self.dir / "g", self.ledger, t, "pending", "ev")
        self.assertEqual((entry["op"], r["challenge_echoed"]), ("accept", True))
        t2 = demo.issue(self.ledger, 2, "ev")
        entry, _ = demo.accept(self.dir / "g", self.ledger, t2, "pass", "ev")
        self.assertEqual((entry["op"], entry["reason"]), ("reject", "stale_challenge"))


@unittest.skipUnless(os.environ.get("E07_V01_ELF") and QEMU, "needs E07_V01_ELF (V01 boot screen) and QEMU")
class QemuV01(Base):
    """Real QEMU run of V01's boot screen with a QMP screendump through the tap."""

    def test_v01_screen_captured_but_unbound(self):
        t = demo.issue(self.ledger, 1, "ev")
        m, record = demo.capture(self.ledger, t, self.dir / "q", qemu=Path(os.environ["E07_V01_ELF"]),
                                 input_addr=0x41000000, at=["TIROL READY"], timeout=10,
                                 expect_file=ROOT / "qa/demos/expect/boot-screen-proposed.json")
        self.assertEqual(len(m["screens"]), 1)
        w, h, rgb = demo.png_decode((self.dir / "q" / "screen-1.png").read_bytes())
        self.assertEqual((w, h), (800, 600))
        self.assertNotIn(".ppm", " ".join(os.listdir(self.dir / "q")))
        # V01 never echoes the challenge: it cannot be graded pass or pending, only fail
        self.assertEqual(self.reason("q", t, grade="pending"), "unbound_challenge")
        self.assertEqual(self.reason("q", t, grade="fail"), "")
        # negative: one pixel changed in the PNG
        (self.dir / "q" / "screen-1.png").write_bytes(demo.png_encode(w, h, bytes([rgb[0] ^ 1]) + rgb[1:]))
        self.assertEqual(self.reason("q", t, grade="fail"), "tampered_screen")
        out = subprocess.run(["pgrep", "-f", "tirol-e07-"], capture_output=True)
        self.assertEqual(out.stdout, b"", "QEMU outlived the capture")


if __name__ == "__main__":
    unittest.main()
