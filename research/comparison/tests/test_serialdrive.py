"""serialdrive: a shell is accepted only when it evaluates the probe."""
import json, os, subprocess, sys, tempfile, unittest
from pathlib import Path

TOOL = Path(__file__).resolve().parents[1] / "tools" / "serialdrive.py"


def drive(console, timeout="20"):
    d = Path(tempfile.mkdtemp())
    (d / "c.sh").write_text(console); os.chmod(d / "c.sh", 0o755)
    (d / "cmds.json").write_text(json.dumps([{"id": "a", "sh": "echo hi; false", "timeout_s": 10}]))
    r = subprocess.run([sys.executable, "-I", str(TOOL), "--script", str(d / "cmds.json"), "--out", str(d / "s.log"),
                        "--min-boot", "0", "--quiet", "1", "--probe-every", "3", "--probe-wait", "3",
                        "--boot-timeout", timeout, "--", str(d / "c.sh")], capture_output=True, text=True, timeout=60)
    return json.loads(r.stdout)


class SerialDrive(unittest.TestCase):
    def test_nul_padded_prompt_is_proven(self):
        # PureDarwin's shell pads its prompt with NULs, spaces and ESC[?2004h (seen in attempt 2).
        res = drive("#!/bin/sh\necho booting\nprintf '\\033[1m#\\033[m\\000\\000   \\033[?2004h\\000\\000'\nexec sh\n")
        self.assertEqual(res["boot"]["status"], "prompt")
        self.assertEqual(res["commands"][0]["status"], "done")
        self.assertEqual(res["commands"][0]["rc"], 1)
        self.assertEqual(res["commands"][0]["output"], "hi\n")

    def test_echo_only_console_is_not_a_shell(self):
        # A console that prints '# ' and echoes input back never evaluates $((6*7)).
        res = drive("#!/bin/sh\nprintf '# '\nexec cat\n", timeout="8")
        self.assertEqual(res["boot"]["status"], "timeout")
        self.assertGreaterEqual(len(res["boot"]["probes"]), 2)
        self.assertEqual(res["commands"], [])


if __name__ == "__main__":
    unittest.main()
