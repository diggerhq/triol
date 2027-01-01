"""End-to-end controls against two independently booted EL1 fixtures."""
import sys
from pathlib import Path
from unittest import TestCase

from ..draft import capture, check_frame, demo, verify

HERE = Path(__file__).resolve().parent
FIXTURE = "X02-1 missing: EL1 scanout fixture only"


def run(out):
    ledger = out / "ledger.jsonl"
    test = TestCase()
    saved = HERE / "evidence"
    verify(saved / "ledger.jsonl", saved / "r10-8ab321eb", "r10-8ab321eb", FIXTURE)
    good, blank = [
        capture(ledger, out / f"{mode}.elf", HERE / "expect.json", FIXTURE)
        for mode in ("window", "background")
    ]
    verify(ledger, out / good, good, FIXTURE)
    with test.assertRaisesRegex(ValueError, "^wrong rung or fixture$"):
        verify(ledger, out / good, good)
    with test.assertRaisesRegex(ValueError, "^stale_challenge$"):
        verify(ledger, out / good, blank, FIXTURE)
    print("replayed window bundle: stale_challenge")
    with test.assertRaisesRegex(ValueError, r"^pixel mismatch at \(64,48\): 1d2b36 expected 000000$"):
        verify(ledger, out / blank, blank, FIXTURE)
    print("fresh background: first mismatch (64,48)")
    # Transplant only the old PNG into the fresh bundle. E07 must reject
    # it even though the window oracle would accept those pixels.
    screen = (out / good / "screen-1.png").read_bytes()
    (out / blank / "screen-1.png").write_bytes(screen)
    with test.assertRaisesRegex(ValueError, "^tampered_screen$"):
        verify(ledger, out / blank, blank, FIXTURE)
    print("transplanted window: tampered_screen")
    w, h, rgb = demo.png_decode(screen)
    with test.assertRaisesRegex(ValueError, "^wrong frame geometry$"):
        check_frame(h, w, rgb)
    with test.assertRaisesRegex(ValueError, r"^pixel mismatch at \(63,48\)"):
        check_frame(w, h, rgb[3:] + rgb[:3])  # shift left one physical pixel
    with test.assertRaisesRegex(ValueError, r"^pixel mismatch at \(799,599\)"):
        check_frame(w, h, rgb[:-1] + b"\0")
    print("wrong dimensions, shifted window and damaged background rejected")


if __name__ == "__main__":
    run(Path(sys.argv[1]))
