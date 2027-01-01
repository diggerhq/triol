"""Host tests for the A10 capture and classifier. Run: python3 -m unittest discover -s tests"""
import json, pathlib, subprocess, sys, tempfile, unittest
HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent
sys.path.insert(0, str(ROOT / "tools"))
import phases  # noqa: E402

class Vectors(unittest.TestCase):
    def test_vectors(self):
        exp = json.loads((HERE / "vectors/expected.json").read_text())
        prof = json.loads((ROOT / exp["profile"]).read_text())
        for name, want in exp["cases"].items():
            with self.subTest(name):
                res = phases.classify(prof, (HERE / "vectors" / name).read_text().splitlines())
                self.assertEqual(res["status"], want["status"], res)
                if "guest_to_final_s" in want:
                    self.assertAlmostEqual(res["guest_to_final_s"], want["guest_to_final_s"], places=3)
                if "missing" in want:
                    self.assertEqual(res["first_divergence"]["missing"], want["missing"])
                if "divergence_key" in want:
                    self.assertIn(want["divergence_key"], res["first_divergence"])

    def test_cli_exit_code(self):
        prof = ROOT / "profiles/puredarwin-arm64-virt-minimal.json"
        ok = subprocess.run([sys.executable, ROOT / "tools/phases.py", prof, HERE / "vectors/pd_pass.log"], capture_output=True)
        bad = subprocess.run([sys.executable, ROOT / "tools/phases.py", prof, HERE / "vectors/pd_panic.log"], capture_output=True)
        self.assertEqual(ok.returncode, 0); self.assertEqual(bad.returncode, 1)

class TsRun(unittest.TestCase):
    def run_ts(self, script, timeout="5"):
        with tempfile.TemporaryDirectory() as d:
            prof = pathlib.Path(d, "p.json"); prof.write_text(json.dumps({"stop": ["login: *$", "(^|\\s)[#$%] *$"]}))
            out = pathlib.Path(d, "o.log")
            subprocess.run([sys.executable, ROOT / "tools/tsrun.py", "--profile", prof, "--out", out,
                            "--timeout", timeout, "--", "sh", "-c", script], check=True, capture_output=True)
            return out.read_text().splitlines()

    def test_stop_marker_kills_child(self):
        lines = self.run_ts("printf 'a\\nhost login: \\n'; sleep 30")
        self.assertTrue(lines[-1].startswith("# tsrun end reason=stop"), lines)

    def test_stop_marker_on_unterminated_prompt(self):
        # A getty prompt has no trailing newline; it must stop promptly with its arrival time.
        lines = self.run_ts("printf 'a\\nhost login: '; sleep 30", timeout="5")
        self.assertTrue(lines[-1].startswith("# tsrun end reason=stop"), lines)
        t, text = lines[-2].split(" ", 1)
        self.assertEqual(text, "host login: "); self.assertLess(float(t), 2.0)

    def test_no_stop_on_partial_line_that_continues(self):
        # Regression: a chunk boundary after "cap #" matched the shell-prompt pattern mid-line.
        lines = self.run_ts("printf 'vendor cap #'; sleep 0.1; printf '1 ok\\n'; sleep 30", timeout="2")
        self.assertTrue(lines[-1].startswith("# tsrun end reason=timeout"), lines)
        self.assertIn("vendor cap #1 ok", lines[0])

    def test_timeout(self):
        lines = self.run_ts("echo a; sleep 30", timeout="1")
        self.assertTrue(lines[-1].startswith("# tsrun end reason=timeout"), lines)

    def test_binary_bytes_and_exit(self):
        lines = self.run_ts("printf '\\377\\376x\\r\\n'; exit 3")
        self.assertIn("x", lines[0]); self.assertTrue(lines[-1].startswith("# tsrun end reason=exit rc=3"), lines)

if __name__ == "__main__":
    unittest.main()
