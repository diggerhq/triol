"""Host tests for check_uefi.py: recorded AAVMF transcripts and mutations that must fail."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_uefi  # noqa: E402
from check import CheckError  # noqa: E402

V = Path(__file__).resolve().parent / "vectors"
GOOD = (V / "uefi-transcript-512.txt").read_text()
MAGIC = (V / "uefi-tamper-magic.txt").read_text()
# tirol-boot from main before A01-1: ignores x0, reads QEMU's leftover DTB at RAM_BASE.
PRE = (V / "uefi-prefix-main-512.txt").read_text()
PRE_INPUT = "33d93451fccf057df6fc24cdc85dfd19"
PRE_LOADS = [{"vaddr": 0x4020_0000, "paddr": 0x4020_0000, "memsz": 0x1_0000},
             {"vaddr": 0x4021_0000, "paddr": 0x4021_0000, "memsz": 0x2_0000}]
INPUT = "1c25bf240937a2543de347532d044ebe"
LOADS = [
    {"vaddr": 0x4020_0000, "paddr": 0x4020_0000, "memsz": 66772},
    {"vaddr": 0x4021_4000, "paddr": 0x4021_4000, "memsz": 12032},
    {"vaddr": 0x4021_8000, "paddr": 0x4021_8000, "memsz": 0x2_0000},
]


def grade(text, inp=INPUT, ram=512, loads=LOADS):
    return check_uefi.grade_positive(text, inp, ram, loads)


class Positive(unittest.TestCase):
    def test_good_transcript_and_crlf(self):
        r = grade(GOOD)
        self.assertEqual(r["rsdp"], "0x5cb43018")
        grade(GOOD.replace("\n", "\r\n"))

    def test_mutations_fail(self):
        mutations = {
            "rsdp-early": ("TIROL UEFI RSDP 0x5cb43018\n", "TIROL UEFI RSDP 0x5cb43000\n"),
            "rsdp-record": ("RSDP 0x5cb43018 rev=2", "RSDP 0x5cb43000 rev=2"),
            "stub-rsdp": ("STUB RSDP 0x5cb43018", "STUB RSDP 0x0"),
            "firmware-dtb": ("DTB 0x0 ST", "DTB 0x48000000 ST"),
            "kernel-dtb": ("fdt=0x0", "fdt=0x48000000"),
            "st": ("st=0x5ffd0018", "st=0x5ffd0000"),
            "block": ("BLOCK 0x000000005cb40000 0x000000005cb41000",
                      "BLOCK 0x000000005cb44000 0x000000005cb45000"),
            "map-outside": ("MAP 0x5cb40078", "MAP 0x5cb41078"),
            "no-xsdt": ("xsdt=0x5cb43f18", "xsdt=0x0"),
            "dtb-span": ("SPAN dtb 0x000000005cb40000", "SPAN dtb 0x000000005cb3c000"),
            "free-overlaps-input": ("SPAN free 0x0000000041004000", "SPAN free 0x0000000041000000"),
            "stub-kernel": ("KERNEL 0x40200000-0x40238000", "KERNEL 0x40300000-0x40338000"),
            "early-line-missing": ("TIROL EL 1\nTIROL UEFI RSDP 0x5cb43018\n", "TIROL EL 1\n"),
            "not-ready": ("TIROL READY", "TIROL PANIC"),
            "ram": ("RAM_MIB 512", "RAM_MIB 256"),
            "twice": ("TIROL UEFI STUB BLOCK", "TIROL UEFI STUB BLOCK 0x1 pages 1\nTIROL UEFI STUB BLOCK"),
        }
        for name, (old, new) in mutations.items():
            with self.subTest(name):
                self.assertIn(old, GOOD)
                with self.assertRaises(CheckError):
                    grade(GOOD.replace(old, new, 1))

    def test_stale_input_and_wrong_elf_fail(self):
        with self.assertRaises(CheckError):
            grade(GOOD, inp="00" * 16)
        with self.assertRaises(CheckError):
            grade(GOOD, loads=LOADS[:2])

    def test_negative_transcript_is_not_positive(self):
        with self.assertRaises(CheckError):
            grade(MAGIC)


class PreFix(unittest.TestCase):
    def test_main_before_fix_fails(self):
        with self.assertRaisesRegex(CheckError, "early RSDP"):
            grade(PRE, PRE_INPUT, 512, PRE_LOADS)

    def test_stale_dtb_plan_fails_on_free_range_alone(self):
        # Even with the handoff lines a fixed kernel prints, the stale-DTB plan hands
        # out firmware memory and must be rejected.
        lines = ("TIROL UEFI RSDP 0x5cb43018\n", "TIROL UEFI BLOCK 0x000000005cb40000 "
                 "0x000000005cb41000 st=0x5ffd0018 key=0x7a5 ebs_attempts=1 fdt=0x0\n"
                 "TIROL UEFI RSDP 0x5cb43018 rev=2 rsdt=0x0 xsdt=0x5cb43f18\n"
                 "TIROL UEFI MAP 0x5cb40078 n=35 desc=48\n")
        text = PRE.replace("TIROL EL 1\n", "TIROL EL 1\n" + lines[0], 1)
        text = text.replace("TIROL INFO", lines[1] + "TIROL INFO", 1)
        text = text.replace("SPAN dtb 0x0000000040000000 0x0000000040100000",
                            "SPAN dtb 0x000000005cb40000 0x000000005cb41000")
        text = text.replace("SPAN dtb_reserved 0x0000000040000000 0x0000000040200000",
                            "SPAN dtb_reserved 0x000000005cb40000 0x000000005cb44000")
        with self.assertRaisesRegex(CheckError, "free range .* contains the RSDP"):
            grade(text, PRE_INPUT, 512, PRE_LOADS)


class Negative(unittest.TestCase):
    def test_named_fail(self):
        check_uefi.grade_negative(MAGIC, "TIROL FAIL UEFI_MAGIC")

    def test_wrong_name_or_trusted_block_fails(self):
        with self.assertRaises(CheckError):
            check_uefi.grade_negative(MAGIC, "TIROL FAIL UEFI_RSDP")
        with self.assertRaises(CheckError):
            check_uefi.grade_negative(GOOD, "TIROL FAIL UEFI_MAGIC")
        trusted = MAGIC.replace("TIROL FAIL", "TIROL UEFI RSDP 0x5cb43018\nTIROL FAIL")
        with self.assertRaises(CheckError):
            check_uefi.grade_negative(trusted, "TIROL FAIL UEFI_MAGIC")
        with self.assertRaises(CheckError):
            check_uefi.grade_negative(MAGIC.replace("TIROL BOOT\n", ""), "TIROL FAIL UEFI_MAGIC")


if __name__ == "__main__":
    unittest.main()
