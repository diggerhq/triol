"""A10-R host tests: prompt marker vectors, LF framing, live tsrun stops. Run: python3 -m unittest discover -s tests"""
import json, pathlib, re, subprocess, sys, tempfile, unittest
HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent
A10 = ROOT.parent / "baselines"
PROFILE = ROOT / "profiles/puredarwin-arm64-virt-minimal-r.json"
sys.path.insert(0, str(ROOT / "tools"))
import classify  # noqa: E402
import phases  # noqa: E402  (A10, via classify's path)

PROF = json.loads(PROFILE.read_text())
PROMPT = next(p for p in PROF["phases"] if p["name"] == "userspace_prompt")["match"]
MARKER = json.loads((HERE / "vectors/marker.json").read_text())["cases"]

class Marker(unittest.TestCase):
    def test_vectors_str_and_bytes(self):
        # phases.py matches str records; tsrun matches the same patterns as bytes. Both must agree.
        for c in MARKER:
            with self.subTest(c["name"]):
                s = any(re.search(p, c["record"]) for p in PROMPT)
                b = any(re.search(p.encode(), c["record"].encode()) for p in PROF["stop"]
                        if p in PROMPT)
                self.assertEqual(s, c["match"]); self.assertEqual(b, c["match"])

    def test_a10_profile_unchanged_apart_from_one_pattern(self):
        a10 = json.loads((A10 / "profiles/puredarwin-arm64-virt-minimal.json").read_text())
        self.assertEqual(PROF["fail"], a10["fail"])
        self.assertEqual(PROF["phases"][:-1], a10["phases"][:-1])
        added = [p for p in PROMPT if p not in a10["phases"][-1]["match"]]
        self.assertEqual(len(added), 1); self.assertEqual(PROF["stop"], a10["stop"] + added)

    def test_a10_marker_misses_escape_prompt(self):
        # Negative control: A10's own prompt patterns do not see the observed zsh prompt.
        a10 = json.loads((A10 / "profiles/puredarwin-arm64-virt-minimal.json").read_text())
        rec = MARKER[0]["record"]
        self.assertFalse(any(re.search(p, rec) for p in a10["phases"][-1]["match"]))

class Framing(unittest.TestCase):
    LOG = HERE / "vectors/a10_cold_replay.log"

    def test_lf_framing_sees_prompt(self):
        res = phases.classify(PROF, classify.records(self.LOG.read_bytes()))
        self.assertEqual(res["status"], "pass", res)
        self.assertAlmostEqual(res["phases"]["userspace_prompt"], 164.771, places=3)

    def test_a10_cli_framing_drops_prompt(self):
        # A10's phases.main splits on CR too; the same transcript and profile time out there.
        r = subprocess.run([sys.executable, A10 / "tools/phases.py", PROFILE, self.LOG], capture_output=True, text=True)
        self.assertEqual(json.loads(r.stdout)["status"], "timeout")

    def test_a10_profile_still_times_out(self):
        a10 = json.loads((A10 / "profiles/puredarwin-arm64-virt-minimal.json").read_text())
        res = phases.classify(a10, classify.records(self.LOG.read_bytes()))
        self.assertEqual(res["status"], "timeout")

    def test_escape_broken_prompt_times_out(self):
        # Replace the editor-ready tail by a truncated escape: no pass.
        data = self.LOG.read_bytes().replace(b"\x1b[?2004h", b"\x1b[?2004")
        self.assertEqual(phases.classify(PROF, classify.records(data))["status"], "timeout")

    def test_cli(self):
        r = subprocess.run([sys.executable, ROOT / "tools/classify.py", PROFILE, self.LOG, "--accel", "tcg",
                            "--emulator-startup-s", "0.1"], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0); out = json.loads(r.stdout)
        self.assertEqual((out["accel"], out["emulator_startup_s"], out["framing"]), ("tcg", 0.1, "lf"))

class TsRunLive(unittest.TestCase):
    """A10's tsrun.py, unmodified, driven with this profile."""
    def run_ts(self, script, timeout="3"):
        with tempfile.TemporaryDirectory() as d:
            out = pathlib.Path(d, "o.log")
            subprocess.run([sys.executable, A10 / "tools/tsrun.py", "--profile", PROFILE, "--out", out,
                            "--timeout", timeout, "--", "sh", "-c", script], check=True, capture_output=True)
            return out.read_bytes().decode().split("\n")[:-1]

    def test_stops_on_unterminated_zle_prompt(self):
        lines = self.run_ts(r"printf 'x\n\033[J# \033[K\033[?2004h'; sleep 30")
        self.assertTrue(lines[-1].startswith("# tsrun end reason=stop"), lines)
        self.assertLess(float(lines[-2].split(" ")[0]), 2.0)

    def test_stops_when_text_follows_prompt_on_same_line(self):
        lines = self.run_ts(r"printf '\033[7m#\033[m  \r \r# \033[K\033[?2004hpdpowerd: hi\n'; sleep 30")
        self.assertTrue(lines[-1].startswith("# tsrun end reason=stop"), lines)

    def test_no_stop_on_partial_prompt(self):
        lines = self.run_ts(r"printf '\033[7m#\033[m  \r \r# \033[K'; sleep 30", timeout="2")
        self.assertTrue(lines[-1].startswith("# tsrun end reason=timeout"), lines)

    def test_no_stop_on_split_escape(self):
        # The editor-ready sequence is split across chunks with a pause shorter than tsrun's quiet window.
        lines = self.run_ts(r"printf '# \033[K\033[?20'; sleep 0.1; printf '04l\n'; sleep 30", timeout="2")
        self.assertTrue(lines[-1].startswith("# tsrun end reason=timeout"), lines)

if __name__ == "__main__":
    unittest.main()
