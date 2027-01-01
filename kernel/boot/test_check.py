"""Host tests for check.py: a recorded-style transcript and mutations that must fail."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check  # noqa: E402

GOOD = (Path(__file__).resolve().parent / "vectors" / "transcript-512.txt").read_text()
INPUT = "00112233445566778899aabbccddeeff"
LOADS = [
    {"vaddr": 0x4020_0000, "paddr": 0x4020_0000, "memsz": 0x4000, "filesz": 0x4000},
    {"vaddr": 0x4020_4000, "paddr": 0x4020_4000, "memsz": 0x4000, "filesz": 0x4000},
    {"vaddr": 0x4020_8000, "paddr": 0x4020_8000, "memsz": 0x2_8000, "filesz": 0},
]


def check_text(text, inp=INPUT, ram=512, loads=LOADS):
    check.validate(check.parse_record(text), inp, ram, loads)


class Record(unittest.TestCase):
    def test_good_transcript_and_crlf(self):
        check_text(GOOD)
        check_text(GOOD.replace("\n", "\r\n"))

    def test_mutations_fail(self):
        mutations = {
            "overlap": ("SPAN stack 0x0000000040208000", "SPAN stack 0x0000000040204000"),
            "unaligned": ("0x0000000041004000 0x0000000060000000", "0x0000000041004010 0x0000000060000000"),
            "free-short": ("SPAN free 0x0000000041004000 0x0000000060000000",
                           "SPAN free 0x0000000041004000 0x0000000050000000"),
            "console": ("SPAN console 0x0000000009000000", "SPAN console 0x0000000009001000"),
            "uppercase": (INPUT, INPUT.upper()),
            "missing-layout": ("TIROL LAYOUT v=0 spans=8\n", ""),
            "extra": ("TIROL READY", "TIROL READY\nTIROL READY"),
            "panic": ("TIROL READY", "TIROL PANIC"),
            "order": ("TIROL SPAN ram", "TIROL SPAN dtb"),
            "v1": ("INFO v=0", "INFO v=1"),
        }
        for name, (old, new) in mutations.items():
            self.assertIn(old, GOOD, name)
            with self.assertRaises(check.CheckError, msg=name):
                check_text(GOOD.replace(old, new, 1))

    def test_stale_input_and_wrong_ram(self):
        with self.assertRaises(check.CheckError):
            check_text(GOOD, inp="ff" * 16)
        with self.assertRaises(check.CheckError):
            check_text(GOOD, ram=256)

    def test_segments_must_match_the_reported_image(self):
        outside = LOADS + [{"vaddr": 0x4100_0000, "paddr": 0x4100_0000, "memsz": 0x10, "filesz": 0x10}]
        short = LOADS[:2]
        moved = [dict(LOADS[0], paddr=0x5000_0000)] + LOADS[1:]
        for loads in (outside, short, moved):
            with self.assertRaises(check.CheckError):
                check_text(GOOD, loads=loads)

    def test_negative_terminal(self):
        check.expect_terminal("TIROL BOOT\nTIROL EL 1\nTIROL RAM_MIB 512\nTIROL PANIC\n", "TIROL PANIC")
        with self.assertRaises(check.CheckError):
            check.expect_terminal("TIROL BOOT\nTIROL EL 1\nTIROL READY\n", "TIROL PANIC")
        with self.assertRaises(check.CheckError):
            check.expect_terminal("TIROL BOOT\nTIROL EL 1\nTIROL LAYOUT v=0 spans=8\nTIROL PANIC\n",
                                  "TIROL PANIC")

    def test_terminal_needs_a_complete_line(self):
        self.assertIsNone(check.TERMINAL.search("TIROL BOOT\nTIROL FAIL GRAN"))
        self.assertIsNone(check.TERMINAL.search("TIROL BOOT\nTIROL READ"))
        self.assertEqual(check.TERMINAL.search("TIROL FAIL GRANULE\n")[1], "FAIL GRANULE")

    def test_elf_reader_rejects_other_files(self):
        with self.assertRaises(check.CheckError):
            check.elf_loads(b"\x7fELF\x01\x01" + bytes(60))


if __name__ == "__main__":
    unittest.main()
