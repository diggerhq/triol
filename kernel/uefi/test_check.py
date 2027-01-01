#!/usr/bin/env python3
"""Self-test for kernel/uefi/check.py: recorded transcripts pass, tampered copies fail."""
import re
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import check  # noqa: E402

V = HERE / "vectors"
KERNEL = (0x4020_0000, 0x4023_0000)  # probe PT_LOAD span recorded with the vector


def lines(name):
    return check.lines_of((V / name).read_bytes())


def grade(ls, ram=512):
    return check.grade_positive(ls, ram, KERNEL)


def sub(ls, pattern, repl, count=1):
    out, n = [], 0
    for line in ls:
        if n < count and re.search(pattern, line):
            line, k = re.subn(pattern, repl, line, count=1)
            n += k
        out.append(line)
    assert n, pattern
    return out


class Positive(unittest.TestCase):
    def setUp(self):
        self.ls = lines("positive-512.log")

    def test_recorded_passes(self):
        facts = grade(self.ls)
        self.assertEqual(facts["ram_kib"], 512 << 10)
        self.assertGreater(facts["descriptors"], 10)

    def fails(self, ls, ram=512, why=""):
        with self.assertRaises(check.Fail) as cm:
            grade(ls, ram)
        self.assertIn(why, str(cm.exception))

    def test_rsdp_not_passed_through(self):
        self.fails(sub(self.ls, r"^TIROL UEFI RSDP 0x5cb43018", "TIROL UEFI RSDP 0x5cb43020"), why="RSDP")

    def test_system_table_mismatch(self):
        self.fails(sub(self.ls, r"st=0x5ffd0018", "st=0x5ffd0030"), why="system table")

    def test_dropped_descriptor(self):
        drop = next(i for i, l in enumerate(self.ls) if l.startswith("TIROL UEFI MEM boot_data"))
        self.fails(self.ls[:drop] + self.ls[drop + 1:], why="MEM lines")

    def test_altered_descriptor(self):
        self.fails(sub(self.ls, r"^(TIROL UEFI MEM boot_data 0x44000000) 0x44020000", r"\1 0x44021000"),
                   why="digest")

    def test_wrong_ram_size(self):
        self.fails(self.ls, ram=1024, why="RAM")

    def test_kernel_not_loader(self):
        self.fails(sub(self.ls, r"kernel=0x40200000-0x40230000", "kernel=0x40200000-0x40240000"),
                   why="kernel")

    def test_duplicate_record(self):
        rs = next(l for l in self.ls if l.startswith("TIROL UEFI RSDP"))
        self.fails(self.ls + [rs], why="exactly one")

    def test_armed_timer(self):
        self.fails(sub(self.ls, r"cntv_ctl=0x0", "cntv_ctl=0x1"), why="timer")

    def test_missing_stub_line(self):
        self.fails([l for l in self.ls if not l.startswith("TIROL UEFI STUB RSDP")], why="exactly one")


class Negative(unittest.TestCase):
    def test_recorded(self):
        for name, want in check.NEGATIVE.items():
            ls = lines(f"negative-{name}.log")
            self.assertEqual(check.grade_negative(ls, want), {"panic": want})
            with self.assertRaises(check.Fail):
                check.grade_negative(ls, "uefi_other")
            # The positive grader must reject a negative transcript.
            with self.assertRaises(check.Fail):
                grade(ls)

    def test_no_panic_fails(self):
        with self.assertRaises(check.Fail):
            check.grade_negative(lines("positive-512.log"), "uefi_stale_map")


class Elf(unittest.TestCase):
    def test_rejects_non_elf(self):
        with self.assertRaises(check.Fail):
            check.pt_load_span(b"MZ" + bytes(62))


if __name__ == "__main__":
    unittest.main()
