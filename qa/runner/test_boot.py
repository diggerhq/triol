import sys
import unittest

from qa.runner.boot import BootError, observe


def probe(script, timeout=2):
    return observe([sys.executable, "-c", script], ["TIROL BOOT", "TIROL READY"], timeout)


class BootProtocol(unittest.TestCase):
    def test_fragmented_and_crlf(self):
        self.assertEqual(probe(r"import os; os.write(1,b'TIROL BOOT\r\nTIR'); "
                               r"os.write(1,b'OL READY\n')"), "TIROL BOOT\nTIROL READY")

    def test_bad_records(self):
        for data in (b"TIROL READY\n", b"TIROL BOOT\nTIROL PANIC\n",
                     b"TIROL BOOT\nTIROL READY", b"TIROL BOOT\nTIROL BOOT\n",
                     b"TIROL FAIL GRANULE\n", b"\xff\n", b"", b"x" * 4200):
            with self.subTest(data=data[:32]), self.assertRaises(BootError):
                probe(f"import os; os.write(1, {data!r})")

    def test_diagnostics_are_not_records(self):
        with self.assertRaisesRegex(BootError, "TIROL READY"):
            probe(r"import os; os.write(2, b'TIROL BOOT\nTIROL READY\n')")

    def test_timeout(self):
        with self.assertRaisesRegex(BootError, "timed out"):
            probe("import time; time.sleep(30)", timeout=0.1)

    def test_bad_limit(self):
        for limit in (0, -2, float('nan'), float('inf')):
            with self.assertRaises(ValueError):
                probe("pass", timeout=limit)
