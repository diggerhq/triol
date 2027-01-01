"""Black-box runner tests. The fake QEMU never boots a guest."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest


class Runner(unittest.TestCase):
    def check(self, script, expected):
        with tempfile.TemporaryDirectory() as tmp:
            fake = Path(tmp) / "qemu"
            fake.write_text("#!/bin/sh\n" + script + "\n")
            fake.chmod(0o700)
            start = time.monotonic()
            p = subprocess.run(
                [sys.executable, str(Path(__file__).with_name("run.py")), "dummy",
                 "--expect", os.devnull, "--expect-drop", "--timeout", "0.3"],
                env=dict(os.environ, QEMU=str(fake)), capture_output=True, text=True, timeout=5)
            self.assertEqual(p.returncode, expected, p.stdout + p.stderr)
            self.assertEqual(p.stdout.splitlines()[-1],
                             "RESULT timeout" if expected == 2 else "RESULT fail")
            if expected == 2:
                self.assertGreaterEqual(time.monotonic() - start, 0.4)

    def test_drop_observation(self):
        begin = "echo 'PTHQ BEGIN seeds=100'\n"
        drop = "echo 'PTHQ DROP_WAITER all_blocked'\n"
        hang = "exec sleep 3"
        for script in ["exit 1", hang, begin + hang, drop + hang,
                       begin + drop + "exit 0", begin + drop + "echo 'PTHQ KPANIC'"]:
            with self.subTest(script=script):
                self.check(script, 1)
        self.check(begin + "sleep 0.1\n" + drop + hang, 2)


if __name__ == "__main__":
    unittest.main()
