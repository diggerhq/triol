"""Run as python3 -m integration.rung10.draft from the repository root."""
import argparse
import json
import os
from pathlib import Path

from qa.demos import demo

HERE = Path(__file__).resolve().parent


def check_frame(width, height, rgb):
    spec = json.loads((HERE / "tests/vector.json").read_text())
    if [width, height] != spec["output"] or len(rgb) != width * height * 3:
        raise ValueError("wrong frame geometry")
    left, top = spec["origin"]
    w, h = spec["size"]
    scale = spec["scale"]
    bg = bytes.fromhex(spec["background"])
    # Expand logical rows independently of the guest's packed XRGB writes.
    for row in range(height):
        line = bg * width
        y = (row - top) // scale
        if 0 <= y < h:
            window = b"".join(bytes((x % 256, y, (x ^ y) % 256)) * scale for x in range(w))
            line = bg * left + window + bg * (width - left - w * scale)
        actual = rgb[row * width * 3:(row + 1) * width * 3]
        if actual != line:
            offset = next(i for i, pair in enumerate(zip(actual, line)) if pair[0] != pair[1])
            x = offset // 3
            pixel = slice(3 * x, 3 * x + 3)
            raise ValueError(f"pixel mismatch at ({x},{row}): "
                             f"{actual[pixel].hex()} expected {line[pixel].hex()}")


def capture(ledger, elf, expect, stand_in=None):
    if not elf.is_file():
        raise FileNotFoundError(elf)
    ticket = demo.issue(ledger, 10, "X02-2 draft")
    os.environ["QEMU"] = str(HERE / "gpu-qemu")
    bundle = ledger.parent / ticket
    manifest, record = demo.capture(ledger, ticket, bundle, qemu=elf, input_addr=0x41000000,
                                    expect_file=expect, at=["T0 END"], stand_in=stand_in)
    print(ticket, stand_in or "ungraded", record["verdict"], manifest["screens"])
    return ticket


def verify(ledger, bundle, ticket, stand_in=None):
    result = demo.verify(bundle, demo.read_ledger(ledger), ticket=ticket, grade="pending")
    if result["status"] != "ok":
        raise ValueError(result["reason"])
    if result["rung"] != 10 or result["stand_in"] != stand_in:
        raise ValueError("wrong rung or fixture")
    if result["verdict"]["class"] != "pass":
        raise ValueError(f"A08 failed: {result['verdict']}")
    screens = json.loads((bundle / "bundle.json").read_text())["screens"]
    if len(screens) != 1 or screens[0]["file"] != "screen-1.png":
        raise ValueError("expected one checkpoint")
    check_frame(*demo.png_decode((bundle / "screen-1.png").read_bytes()))
    print(ticket, "E07 bound, 480000 pixels matched (ungraded)")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ledger", type=Path)
    sub = parser.add_subparsers(dest="action", required=True)
    run = sub.add_parser("capture")
    run.add_argument("elf", type=Path)
    run.add_argument("expect", type=Path)
    replay = sub.add_parser("verify")
    replay.add_argument("ticket")
    args = parser.parse_args()
    ticket = (capture(args.ledger, args.elf, args.expect)
              if args.action == "capture" else args.ticket)
    verify(args.ledger, args.ledger.parent / ticket, ticket)


if __name__ == "__main__":
    main()
