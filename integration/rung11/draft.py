"""Ungraded rung 11 capture and offline replay. See README for the trusted inputs."""
import argparse
import json
import os
from pathlib import Path
from unittest.mock import patch

from PIL import Image, ImageChops
from qa.demos import demo

GOLDEN = "518dfad1efe7438efe1c936582392438ad0f9317b5600dc5c9221dc05c1ef2f9"
DISPLAY = "X02-2 display: -global virtio-mmio.force-legacy=false -device virtio-gpu-device,xres=800,yres=600"


def compare(frame, golden, origin):
    width, height, rgb = frame
    x, y = origin
    if (width, height) != (800, 600) or len(rgb) != width * height * 3:
        raise ValueError("wrong screen geometry")
    if not (0 <= x <= width - 640 and 0 <= y <= height - 160):
        raise ValueError("crop outside screen")
    if demo.sha256_file(golden) != GOLDEN:
        raise ValueError("wrong Q03-2 golden")
    with Image.open(golden) as ref:
        if ref.size != (640, 160) or ref.mode != "RGBA" or ref.getchannel("A").getextrema() != (255, 255):
            raise ValueError("expected opaque RGBA text")
        crop = Image.frombytes("RGB", (width, height), rgb).crop((x, y, x + 640, y + 160))
        diff = ImageChops.difference(crop, ref.convert("RGB"))
        peak = max(high for low, high in diff.getextrema())
        if peak > 16:
            raise ValueError(f"text mismatch peak={peak}/255")
        return peak


def capture(ledger, elf, expect, launcher, stand_in=None, checkpoint="T0 END"):
    if not elf.is_file() or not os.access(launcher, os.X_OK):
        raise ValueError("need ELF and executable X02-2 launcher")
    ticket = demo.issue(ledger, 11, "Q03-4 draft")
    print(ticket, stand_in or "ungraded", flush=True)
    with patch.dict(os.environ, QEMU=str(launcher.resolve()), TIROL_MACHINE="virt-8.2"):
        demo.capture(ledger, ticket, ledger.parent / ticket, qemu=elf, input_addr=0x41000000,
                     expect_file=expect, at=[checkpoint], stand_in=stand_in)
    return ticket


def verify(ledger, bundle, ticket, golden, origin, expect, stand_in=None):
    result = demo.verify(bundle, demo.read_ledger(ledger), ticket=ticket, grade="pending")
    if result["status"] != "ok":
        raise ValueError(result["reason"])
    if result["rung"] != 11 or result["stand_in"] != stand_in:
        raise ValueError("wrong rung or fixture")
    if result["verdict"]["class"] != "pass":
        raise ValueError(f"A08 failed: {result['verdict']}")
    manifest = json.loads((bundle / "bundle.json").read_text())
    if manifest["record"] != "run.json" or [s["file"] for s in manifest["screens"]] != ["screen-1.png"]:
        raise ValueError("expected one E07 checkpoint")
    record = json.loads((bundle / "run.json").read_text())
    profile = record["profile"]
    if (profile["name"] != "qemu-virt-tcg" or profile["at"] != ["T0 END"]
            or profile["machine"] != "virt-8.2" or profile["input_addr"] != "0x41000000"
            or DISPLAY not in demo.stderr_text(record).splitlines()):
        raise ValueError("wrong GPU capture profile")
    if record["expected"] != json.loads(expect.read_text()):
        raise ValueError("wrong T0 sequence")
    frame = demo.png_decode((bundle / "screen-1.png").read_bytes())
    peak = compare(frame, golden, origin)
    print(ticket, stand_in or "ungraded", f"E07 bound, text peak={peak}/255", profile["elf_sha256"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ledger", type=Path)
    parser.add_argument("golden", type=Path)
    parser.add_argument("expect", type=Path)
    sub = parser.add_subparsers(dest="action", required=True)
    run = sub.add_parser("capture")
    run.add_argument("elf", type=Path)
    run.add_argument("launcher", type=Path)
    sub.add_parser("verify").add_argument("ticket")
    args = parser.parse_args()
    ticket = (capture(args.ledger, args.elf, args.expect, args.launcher)
              if args.action == "capture" else args.ticket)
    verify(args.ledger, args.ledger.parent / ticket, ticket, args.golden, (32, 24), args.expect)


if __name__ == "__main__":
    main()
