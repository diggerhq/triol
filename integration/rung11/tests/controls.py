"""Reproduce Q03-3 loader failure, then exercise two EL1 scanout fixtures."""
import shutil
import sys
from pathlib import Path

from .. import draft

HERE = Path(__file__).resolve().parent
LABEL = "Q03-3 stand-in: EL1 scanout of host-rendered pixels or blank control"
EXPECT = HERE / "expect.json"


def reject(reason, check, *args):
    try:
        check(*args)
    except ValueError as exc:
        if not str(exc).startswith(reason):
            raise
        print("rejected", exc)
    else:
        raise AssertionError(f"missed {reason}")


def checks(root, golden):
    fault = root / "fault.jsonl"
    ticket, = draft.demo.tickets(draft.demo.read_ledger(fault))
    bundle = root / ticket
    reject("unbound_challenge", draft.verify, fault, bundle, ticket, golden, (32, 24), EXPECT)
    if not (bundle / "transcript.txt").read_bytes().endswith(b"T0 FAULT 1 LC_RPATH\n"):
        raise AssertionError("Q03-3 first divergence changed")
    print(ticket, "BLOCKED before challenge: LC_RPATH")

    ledger = root / "ledger.jsonl"
    text, blank = list(draft.demo.tickets(draft.demo.read_ledger(ledger)))
    args = golden, (32, 24), EXPECT
    draft.verify(ledger, root / text, text, *args, LABEL)
    reject("wrong rung or fixture", draft.verify, ledger, root / text, text, *args)
    reject("stale_challenge", draft.verify, ledger, root / text, blank, *args, LABEL)
    reject("text mismatch peak=255/255", draft.verify, ledger, root / blank, blank, *args, LABEL)


if __name__ == "__main__":
    work = Path(sys.argv[1])
    golden = work / "text/golden.png"
    ledger = work / "ledger.jsonl"
    saved = HERE / "evidence"
    checks(saved, golden)
    draft.capture(work / "fault.jsonl", work / "hello.elf",
                  Path("integration/dynamic/expect/dynamic.json"),
                  work / "gpu/gpu-qemu", checkpoint="T0 FAULT")
    for mode in ("window", "blank"):
        draft.capture(ledger, work / f"{mode}.elf", EXPECT, work / "gpu/gpu-qemu", LABEL)
    checks(work, golden)
    text, blank = list(draft.demo.tickets(draft.demo.read_ledger(ledger)))
    swapped = work / "swapped"
    shutil.copytree(work / blank, swapped)
    shutil.copyfile(work / text / "screen-1.png", swapped / "screen-1.png")
    reject("tampered_screen", draft.verify, ledger, swapped, blank, golden, (32, 24), EXPECT, LABEL)

    width, height, rgb = draft.demo.png_decode((work / text / "screen-1.png").read_bytes())
    pixels = bytearray(rgb)
    corner = 3 * ((24 + 159) * width + 32 + 639) + 2
    frame = width, height, bytes(pixels)
    reject("text mismatch peak=", draft.compare, frame, golden, (33, 24))
    pixels[corner] = 239
    if draft.compare((width, height, bytes(pixels)), golden, (32, 24)) != 16:
        raise AssertionError("tolerance boundary")
    pixels[corner] = 238
    reject("text mismatch peak=17/255", draft.compare, (width, height, bytes(pixels)), golden, (32, 24))
