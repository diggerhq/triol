"""Host tests for check.py: recorded transcripts must pass, and every mutation must fail."""
from collections import Counter
import json
from pathlib import Path
import sys
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import check  # noqa: E402

V = HERE / "vectors"
GOOD = (V / "serial-512.txt").read_text()
SYMS = {k: int(v, 16) for k, v in json.loads((V / "symbols.json").read_text()).items()}


def run(text, failing=None, syms=SYMS):
    check.validate(check.parse(text), syms, failing)


class Transcript(unittest.TestCase):
    def test_recorded_runs_pass(self):
        run(GOOD)
        run(GOOD.replace("\n", "\r\n"))
        for name, failing in check.NEGATIVE.items():
            run((V / f"serial-{name}.txt").read_text(), failing)

    def test_negative_builds_are_not_clean(self):
        for name in check.NEGATIVE:
            with self.assertRaises(check.CheckError, msg=name):
                run((V / f"serial-{name}.txt").read_text())
        with self.assertRaises(check.CheckError):
            run(GOOD, Counter({"protect-then-write": 1}))

    def test_wrong_symbols_fail(self):
        for sym in check.SYMBOLS:
            bad = dict(SYMS, **{sym: SYMS[sym] + check.PAGE})
            with self.assertRaises(check.CheckError, msg=sym):
                run(GOOD, syms=bad)

    def test_mutations_fail(self):
        mutations = {
            # Evidence the guest marked PASS but the checker must reject on its own.
            "text-writable": ("text 0xffff800040200000 e1w at=fault:0x0f", "text 0xffff800040200000 e1w at=ok:0x40200000"),
            "rodata-el0": ("rodata 0xffff800040218000 e0r at=fault:0x0f", "rodata 0xffff800040218000 e0r at=ok:0x40218000"),
            "nonlinear": ("free 0xffff80005fffc000 e1r at=ok:0x5fffc000", "free 0xffff80005fffc000 e1r at=ok:0x5fff8000"),
            "guard-mapped": ("stack-guard 0xffff8000402a4000 at=fault:0x07", "stack-guard 0xffff8000402a4000 at=ok:0x402a4000"),
            "user-text-writable": ("text 0x100000000 e0w at=fault:0x0f", "text 0x100000000 e0w at=ok:0x41004000"),
            "user-guard-mapped": ("guard 0x10000c000 e0r at=fault:0x07", "guard 0x10000c000 e0r at=ok:0x41010000"),
            "user-shared-frame": ("data 0x100004000 e0r at=ok:0x41008000", "data 0x100004000 e0r at=ok:0x41004000"),
            "exec-data-ran": ("exec-data PASS ec=0x20 fsc=0x0f", "exec-data PASS ec=0x15 fsc=0x00"),
            "write-text-ok": ("write-text PASS ec=0x24 fsc=0x0f wnr=1", "write-text PASS ec=0x15 fsc=0x00 wnr=0"),
            "guard-level": ("CHECK guard PASS ec=0x24 fsc=0x07", "CHECK guard PASS ec=0x24 fsc=0x06"),
            "kernel-uart": ("kernel-uart PASS ec=0x24 fsc=0x0f", "kernel-uart PASS ec=0x15 fsc=0x00"),
            "stale-tlb": ("protect-then-write PASS ec=0x24 fsc=0x0f wnr=1", "protect-then-write PASS ec=0x15 fsc=0x00 wnr=0"),
            "stale-icache": ("icache-after PASS ec=0x15 fsc=0x00 wnr=0 far=0x100004000 elr=0x100000024 x1=0x2",
                             "icache-after PASS ec=0x15 fsc=0x00 wnr=0 far=0x100004000 elr=0x100000024 x1=0x1"),
            "asid-leak": ("asid2-no-data PASS ec=0x24 fsc=0x07", "asid2-no-data PASS ec=0x15 fsc=0x00"),
            "rollback-leak": ("table@1 r=Err(OutOfMemory) frames=4/4 tables=6/6", "table@1 r=Err(OutOfMemory) frames=4/4 tables=7/6"),
            "rollback-ok": ("frame@0 r=Err(OutOfMemory)", "frame@0 r=Ok(())"),
            "clean-leak": ("clean PASS frames=0 tables=0", "clean PASS frames=0 tables=1"),
            "alias-writable": ("text-alias-ro PASS kva=0xffff800041004000 e1w=fault:0x0f", "text-alias-ro PASS kva=0xffff800041004000 e1w=ok:0x41004000"),
            "wx-partial": ("kernel-wx PASS pages=31922", "kernel-wx PASS pages=31921"),
            "kmap-wx": ("MMU KMAP text 0x40200000 0x40218000 k-rx", "MMU KMAP text 0x40200000 0x40218000 k-rwx"),
            "kmap-guard": ("MMU KMAP rw 0x4021c000 0x402a4000", "MMU KMAP rw 0x4021c000 0x402a8000"),
            "kmap-overlap": ("MMU KMAP console 0x9000000 0x9004000", "MMU KMAP console 0x40000000 0x40004000"),
            "idmap-high": ("MMU KMAP boot-idmap 0x40200000 0x40204000 k-rx ttbr0", "MMU KMAP boot-idmap 0x40200000 0x40204000 k-rx ttbr1"),
            "tcr-4k": ("tcr=0x57511b511", "tcr=0x575113511"),
            "no-wxn": ("sctlr=0xcd183d", "sctlr=0xc5183d"),
            "mair": ("mair=0x4ff", "mair=0xff"),
            "low-pc": ("MMU ON pc=0xffff800040205e84", "MMU ON pc=0x40205e84"),
            "guest-fail": ("MMU CHECK clean PASS", "MMU CHECK clean FAIL"),
            "fails-count": ("MMU END fails=0", "MMU END fails=1"),
            "truncated": ("MMU END fails=0", ""),
            "panic": ("MMU COUNTS", "TIROL PANIC oops\nMMU COUNTS"),
            "dropped-check": ("MMU CHECK alias-scan-final PASS kernel=31922\n", ""),
            "duplicate-check": ("MMU CHECK alias-scan-final PASS kernel=31922\n",
                                "MMU CHECK alias-scan-final PASS kernel=31922\n" * 2),
            "ram-size": ("TIROL RAM_MIB 512", "TIROL RAM_MIB 256"),
        }
        for name, (old, new) in mutations.items():
            self.assertIn(old, GOOD, name)
            with self.assertRaises(check.CheckError, msg=name):
                run(GOOD.replace(old, new, 1))


if __name__ == "__main__":
    unittest.main()
