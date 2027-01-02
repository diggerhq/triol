"""N02-1 draft only. Keep A08's wire oracle independent of stderr normalization."""
import json
from pathlib import Path
import re
import sys

from qa.demos import demo

MESSAGE = b"Hello, Tirol\n"
STAMP = b"2027-01-01 00:00:00.000 rung7[1:2] "
PREFIX = re.compile(rb"[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2}\.[0-9]{3}"
                    rb" rung7\[[0-9]+:[0-9]+\] ")


def matches(stderr):
    prefix = PREFIX.match(stderr)
    return prefix is not None and stderr[prefix.end():] == MESSAGE


def controls():
    if not matches(b"2026-12-31 23:59:59.999 rung7[44:567] " + MESSAGE):
        raise ValueError("variable prefix rejected")
    for bad in (STAMP + b"Hello, World\n", STAMP + MESSAGE + b"extra",
                STAMP + MESSAGE.rstrip(), STAMP.replace(b"rung7", b"other") + MESSAGE,
                b"garbage " + STAMP + MESSAGE, MESSAGE):
        if matches(bad):
            raise ValueError(f"overbroad mask accepted {bad!r}")


def verify(directory):
    ledger = demo.read_ledger(directory / "ledger.jsonl")
    first, second = ledger
    if first["rung"] != 7 or second["rung"] != 7 or first["challenge"] == second["challenge"]:
        raise ValueError("expected two distinct rung 7 challenges")
    bundle = directory / "draft"
    result = demo.verify(bundle, ledger, ticket=first["ticket"], grade="pending")
    if result["status"] != "ok" or result["verdict"]["class"] != "pass":
        raise ValueError(result)
    expected = json.loads((Path(__file__).parent / "evidence/expect.json").read_text())
    if json.loads((bundle / "run.json").read_text())["expected"] != expected:
        raise ValueError("wrong wire oracle")
    replay = demo.verify(bundle, ledger, ticket=second["ticket"], grade="pending")
    if replay["reason"] != "stale_challenge":
        raise ValueError(replay)
    lines = (bundle / "transcript.txt").read_bytes().splitlines()
    wire = b"T0 DATA 1 2 "
    stderr = b"".join(bytes.fromhex(line[len(wire):].decode("ascii"))
                      for line in lines if line.startswith(wire))
    if not matches(stderr) or b"T0 EXIT 1 0" not in lines:
        raise ValueError((stderr, lines))
    print(first["ticket"], stderr, "exit 0, replay rejected:", replay["reason"])


def capture(directory, elf):
    ledger = directory / "ledger.jsonl"
    ticket = demo.issue(ledger, 7, "N02-1 draft")
    expect = Path(__file__).parent / "evidence/expect.json"
    demo.capture(ledger, ticket, directory / "draft", qemu=str(elf), input_addr=0x41000000,
                 expect_file=expect, stand_in="tests/provider.c replaces R01/R03/N02")
    demo.issue(ledger, 7, "N02-1 replay control")
    verify(directory)


if __name__ == "__main__":
    controls()
    if len(sys.argv) == 3:
        capture(Path(sys.argv[1]), sys.argv[2])
    else:
        verify(Path(sys.argv[1]))
