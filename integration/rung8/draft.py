"""Capture and independently recheck an ungraded E07 rung 8 draft."""
import argparse
import json
from pathlib import Path
import re

from qa.demos import demo

EXPECT = Path(__file__).with_name("expect.json")
ADDRESS = 0x41000000


def capture(root, elf, digest, *, stand_in=None):
    if demo.sha256_file(elf) != digest:
        raise ValueError("ELF does not match the supplied pin")
    ledger = root / "ledger.jsonl"
    root.mkdir(parents=True, exist_ok=True)
    ticket = demo.issue(ledger, 8, "L16-1-3-1 draft")
    print(f"ticket {ticket} ELF {digest}")
    demo.capture(ledger, ticket, root / ticket, qemu=elf, input_addr=ADDRESS,
                 expect_file=EXPECT, stand_in=stand_in)
    return ticket


def verify(root, ticket, digest, *, stand_in=None):
    if not re.fullmatch(r"r8-[0-9a-f]{8}", ticket):
        raise ValueError("invalid rung 8 ticket")
    bundle = root / ticket
    ledger = demo.read_ledger(root / "ledger.jsonl")
    result = demo.verify(bundle, ledger, ticket=ticket, grade="pending")
    if result["status"] != "ok":
        raise ValueError(result["reason"])
    if result["rung"] != 8 or result["stand_in"] != stand_in:
        raise ValueError("wrong rung or stand-in")
    record = json.loads((bundle / "run.json").read_bytes())
    profile = record["profile"]
    if (profile.get("elf_sha256") != digest or profile.get("machine") != "virt-8.2"
            or profile.get("name") != "qemu-virt-tcg"
            or profile.get("input_addr") != hex(ADDRESS)):
        raise ValueError("wrong guest or QEMU profile")
    # E07 reproduces even a failing verdict, using the bundle's own expectation.
    # Require both the local expectation and a successful replay.
    expected = json.loads(EXPECT.read_bytes())
    if record["expected"] != expected:
        raise ValueError("unexpected transcript specification")
    observed = result["verdict"]
    if observed["status"] != "pass":
        raise ValueError(f"transcript mismatch: {observed['detail']}")
    print(f"verified {ticket} {stand_in or 'ungraded draft'} {result['bundle_sha256']}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("elf_sha256")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--capture", type=Path, metavar="ELF")
    mode.add_argument("--verify", metavar="TICKET")
    args = parser.parse_args()
    try:
        ticket = args.verify or capture(args.root, args.capture, args.elf_sha256)
        verify(args.root, ticket, args.elf_sha256)
    except (ValueError, OSError, KeyError) as exc:
        parser.exit(1, f"draft rejected: {exc}\n")
