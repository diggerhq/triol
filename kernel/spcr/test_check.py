#!/usr/bin/env python3
"""Self-tests for check.py's graders: each must reject what it exists to catch."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check  # noqa: E402

GOOD = ("TIROL BOOT\nTIROL SPCR v=0 rev=2 type=0x03 iface=pl011 base=0x0000000009000000 width=32 "
        "access=3 baud=9600 gsiv=33 table=0x402117c7\nTIROL CONSOLE SPCR\nTIROL READY\n")


class Graders(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check.grade_ok(GOOD, 0x0900_0000)["base"], "0x9000000")
        self.assertEqual(check.grade_ok(GOOD.replace("\n", "\r\n"), 0x0900_0000)["type"], "03")

    def test_wrong_base_rejected(self):
        with self.assertRaises(check.CheckError):
            check.grade_ok(GOOD, 0x0904_0000)

    def test_extra_or_missing_lines_rejected(self):
        for text in ["", GOOD + "junk\n", GOOD.replace("TIROL CONSOLE SPCR\n", ""), "TIROL BOOT\n"]:
            with self.assertRaises(check.CheckError):
                check.grade_ok(text, 0x0900_0000)

    def test_silence_is_not_a_named_failure(self):
        with self.assertRaises(check.CheckError):
            check.grade_fail("", "TIROL FAIL SPCR_INTERFACE 0x0")
        with self.assertRaises(check.CheckError):
            check.grade_fail("TIROL PANIC\n", "TIROL FAIL SPCR_INTERFACE 0x0")
        self.assertEqual(check.grade_fail("TIROL FAIL SPCR_INTERFACE 0x0\n", "TIROL FAIL SPCR_INTERFACE 0x0"),
                         {"line": "TIROL FAIL SPCR_INTERFACE 0x0"})

    def test_output_on_wrong_port_rejected(self):
        with self.assertRaises(check.CheckError):
            check.empty(GOOD)


if __name__ == "__main__":
    unittest.main()
