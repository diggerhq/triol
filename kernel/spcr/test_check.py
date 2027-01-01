#!/usr/bin/env python3
"""Self-tests for check.py's graders: each must reject what it exists to catch."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check  # noqa: E402

STUB = ["BdsDxe: loading Boot0001", "TIROL UEFI STUB RSDP 0x5bef0018 DTB 0x0 ok"]
GUEST = ["TIROL SPCR HANDOFF block=0x5bd00000 rsdp=0x5bef0018 dtb=0x0 ram_spans=3",
         "TIROL SPCR CONSOLE type=pl011 base=0x9000000 access=3 width=32 gsiv=33 baud=3 rev=2 table=0x5bee0000",
         "T0 BOOT 14", "T0 END"]
FAIL = ["TIROL ACPI FAIL SPCR_INTERFACE SPCR 0x5bee0000", "T0 PANIC spcr SPCR_INTERFACE"]


class Graders(unittest.TestCase):
    def test_good(self):
        lines = STUB + GUEST
        self.assertEqual(check.grade_boot(lines, lines, 0x9000000, 0x9000000)["base"], "0x9000000")

    def test_wrong_base_rejected(self):
        with self.assertRaises(check.Fail):
            check.grade_boot(STUB + GUEST, STUB + GUEST, 0x9040000)
        with self.assertRaises(check.Fail):
            check.grade_boot(STUB + GUEST, STUB + GUEST, 0x9000000, 0x9040000)

    def test_missing_or_extra_lines_rejected(self):
        for g in [GUEST[:3], GUEST[1:], GUEST + ["T0 END"], GUEST[:2] + ["TIROL ACPI FAIL X SPCR 0x0"] + GUEST[2:]]:
            with self.assertRaises(check.Fail):
                check.grade_boot(STUB + g, STUB + g, 0x9000000)

    def test_not_through_the_stub_rejected(self):
        with self.assertRaises(check.Fail):
            check.grade_boot(GUEST, GUEST, 0x9000000)

    def test_guest_line_on_the_early_port_rejected(self):
        moved = [GUEST[0], GUEST[1].replace("0x9000000", "0x9040000")] + GUEST[2:]
        self.assertEqual(check.grade_boot(moved, STUB, 0x9040000)["base"], "0x9040000")
        with self.assertRaises(check.Fail):
            check.grade_boot(moved, STUB + ["T0 BOOT 14"], 0x9040000)

    def test_silence_is_not_a_named_failure(self):
        self.assertTrue(check.grade_negative(STUB + FAIL, "SPCR_INTERFACE", None))
        for lines in [STUB, STUB + FAIL[1:], STUB + FAIL[:1], STUB + FAIL + GUEST[2:], FAIL]:
            with self.assertRaises(check.Fail):
                check.grade_negative(lines, "SPCR_INTERFACE", None)
        with self.assertRaises(check.Fail):
            check.grade_negative(STUB + FAIL, "SPCR_NOT_UART", None)


if __name__ == "__main__":
    unittest.main()
