"""Host tests for check.py: recorded transcripts must pass, mutations must fail."""
from pathlib import Path
import struct
import sys
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import check  # noqa: E402

BOOT = (HERE / "vectors" / "transcript-boot.txt").read_text().splitlines()
SPCR = (HERE / "vectors" / "transcript-spcr-unmapped.txt").read_text().splitlines()
REF = {"gicd": 0x0800_0000, "gicr": 0x080A_0000, "gicr_len": 0xF6_0000, "el1_phys": 30,
       "el1_virt": 27, "el2_phys": 26, "uart": 0x0900_0000, "uart_gsiv": 33}


def sub(lines, old, new):
    text = "\n".join(lines)
    assert old in text, old
    return text.replace(old, new, 1).splitlines()


def fdt(nodes):
    """Tiny FDT writer: nodes = [(name, {prop: bytes}, [children])]."""
    strings, st = bytearray(), bytearray()

    def soff(name):
        k = strings.find(name.encode() + b"\0")
        if k < 0:
            k = len(strings)
            strings.extend(name.encode() + b"\0")
        return k

    def node(name, props, kids):
        n = name.encode() + b"\0"
        st.extend(struct.pack(">I", 1) + n + b"\0" * (-len(n) % 4))
        for p, v in props.items():
            st.extend(struct.pack(">III", 3, len(v), soff(p)) + v + b"\0" * (-len(v) % 4))
        for k in kids:
            node(*k)
        st.extend(struct.pack(">I", 2))

    node("", {}, nodes)
    st.extend(struct.pack(">I", 9))
    off_struct = 40 + 16
    off_strings = off_struct + len(st)
    hdr = struct.pack(">10I", 0xD00DFEED, off_strings + len(strings), off_struct, off_strings,
                      40, 17, 16, 0, len(strings), len(st))
    return hdr + b"\0" * 16 + bytes(st) + bytes(strings)


def u32s(*v):
    return struct.pack(f">{len(v)}I", *v)


def virt_dtb(uart="/pl011@9000000", timer_ppis=(13, 14, 11, 10)):
    irq = b"".join(u32s(1, p, 4) for p in timer_ppis)
    return fdt([
        ("chosen", {"stdout-path": uart.encode() + b"\0"}, []),
        ("intc@8000000", {"compatible": b"arm,gic-v3\0",
                          "reg": u32s(0, 0x0800_0000, 0, 0x1_0000, 0, 0x080A_0000, 0, 0xF6_0000)}, []),
        ("timer", {"compatible": b"arm,armv7-timer\0arm,armv8-timer\0", "interrupts": irq}, []),
        ("pl011@9000000", {"compatible": b"arm,pl011\0arm,primecell\0",
                           "reg": u32s(0, 0x0900_0000, 0, 0x1000), "interrupts": u32s(0, 1, 4)}, []),
    ])


class Reference(unittest.TestCase):
    def test_virt_facts(self):
        self.assertEqual(check.reference(virt_dtb()), REF)

    def test_reference_refuses_odd_trees(self):
        with self.assertRaises(check.Fail):
            check.reference(virt_dtb(uart="/nowhere"))
        with self.assertRaises(check.Fail):
            check.reference(b"\0" * 64)
        self.assertNotEqual(check.reference(virt_dtb(timer_ppis=(13, 15, 11, 10))), REF)


class Boot(unittest.TestCase):
    def test_recorded_boot_passes(self):
        check.grade_boot(BOOT, REF)
        check.grade_boot(["firmware noise"] + BOOT, REF)

    def test_mutations_fail(self):
        mutations = [
            ("gicd=0x8000000", "gicd=0x8010000"),
            ("gicr=0x80a0000", "gicr=0x80b0000"),
            ("el1_phys=30", "el1_phys=29"),
            ("el1_virt=27", "el1_virt=28"),
            ("base=0x9000000", "base=0x9001000"),
            ("gsiv=33", "gsiv=34"),
            ("type=pl011", "type=sbsa"),
            ("USE uart=0x9000000", "USE uart=0x9001000"),
            ("gicd_pidr2=0x3b", "gicd_pidr2=0x2b"),
            ("gicr_aff=0x0", "gicr_aff=0x1"),
            ("counter_moves=1", "counter_moves=0"),
            ("partial=0", "partial=1"),
            ("VMBUS absent", "VMBUS \\_SB_.VMBS"),
            ("dtb=0x0", "dtb=0x48000000"),
            ("HANDOFF block=0x5cb40000 rsdp=0x5cb43018", "HANDOFF block=0x5cb40000 rsdp=0x5cb44018"),
            ("TIROL UEFI STUB RSDP", "TIROL UEFI STUB RSDT"),
            ("T0 BOOT 14", "T0 BOOT 13"),
            ("T0 END", "T0 ENDS"),
        ]
        for old, new in mutations:
            with self.subTest(old=old), self.assertRaises(check.Fail):
                check.grade_boot(sub(BOOT, old, new), REF)

    def test_structure_fails(self):
        cases = {
            "output after BOOT": BOOT + ["late"],
            "no END": BOOT[:-1],
            "no BOOT": [l for l in BOOT if l != "T0 BOOT 14"],
            "END before BOOT": BOOT[:-2] + ["T0 END", "T0 BOOT 14"],
            "panic": BOOT[:-1] + ["T0 PANIC acpi X", "T0 BOOT 14"],
            "two GIC lines": BOOT[:-1] + [l for l in BOOT if l.startswith("TIROL ACPI GIC")] + BOOT[-1:],
            "empty": [],
        }
        for name, lines in cases.items():
            with self.subTest(name), self.assertRaises(check.Fail):
                check.grade_boot(lines, REF)
        with self.assertRaises(check.Fail):
            check.grade_boot(BOOT, REF, vmbus="present")


class Negative(unittest.TestCase):
    def test_recorded_refusal_passes(self):
        check.grade_negative(SPCR, "SPCR_UNMAPPED", "SPCR", 0x0904_0000)

    def test_wrong_refusals_fail(self):
        cases = [
            (SPCR, "GICD_UNMAPPED", "APIC", 0x0904_0000),
            (SPCR, "SPCR_UNMAPPED", "SPCR", 0x0904_1000),
            (SPCR + ["T0 BOOT 14"], "SPCR_UNMAPPED", "SPCR", None),
            (SPCR[:-1], "SPCR_UNMAPPED", "SPCR", None),
            ([l for l in SPCR if "FAIL" not in l], "SPCR_UNMAPPED", "SPCR", None),
            (SPCR[:2], "SPCR_UNMAPPED", "SPCR", None),
            ([l for l in SPCR if "HANDOFF" not in l], "SPCR_UNMAPPED", "SPCR", None),
        ]
        for lines, name, sig, addr in cases:
            with self.subTest(lines=lines[-1:], name=name), self.assertRaises(check.Fail):
                check.grade_negative(lines, name, sig, addr)


class Dump(unittest.TestCase):
    def test_duplicate_listing_kept_once_and_gaps_fail(self):
        lines = ["TIROL ACPI RSDP 0x1000 rev=2",
                 "TIROL ACPI HEX RSDP 0 " + "00" * 36,
                 "TIROL ACPI BLOB PPTT 0x2000 4", "TIROL ACPI HEX PPTT 0 01020304",
                 "TIROL ACPI BLOB PPTT 0x2000 4", "TIROL ACPI HEX PPTT 0 01020304"]
        text, blobs = check.dump_to_acpidump(lines)
        self.assertEqual(text.count("PPTT @"), 1)
        self.assertEqual(bytes(blobs["PPTT"]), b"\1\2\3\4")
        for bad in (lines[:-1], sub(lines, "HEX PPTT 0 01020304", "HEX PPTT 1 01020304"), lines[2:]):
            with self.assertRaises(check.Fail):
                check.dump_to_acpidump(bad)


if __name__ == "__main__":
    unittest.main()
