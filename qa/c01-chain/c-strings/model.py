# SPDX-License-Identifier: Apache-2.0
"""Synthetic LP64 C-locale oracle. Byte offsets are relative to input start."""
import random
import re

SEED = 0x10511
INITIAL = 42
ERANGE = 34
SPACE = b" \t\n\v\f\r"
HEX = re.compile(rb"0[xX](?=[0-9a-fA-F])")
DIGITS = {8: re.compile(rb"[0-7]+"), 10: re.compile(rb"[0-9]+"),
          16: re.compile(rb"[0-9a-fA-F]+")}


def number(raw, base, unsigned):
    s = raw.partition(b"\0")[0]
    tail = s.lstrip(SPACE)
    negative = tail.startswith(b"-")
    if tail.startswith((b"+", b"-")):
        tail = tail[1:]
    if base in (0, 16) and HEX.match(tail):
        tail, base = tail[2:], 16
    elif base == 0:
        base = 8 if tail.startswith(b"0") else 10
    match = DIGITS[base].match(tail)
    if not match:
        return 0, 0, INITIAL
    end = len(s) - len(tail) + match.end()
    value = int(match[0], base)
    low, high = (0, 2**64 - 1) if unsigned else (-2**63, 2**63 - 1)
    if negative and not unsigned:
        value = -value
    if not low <= value <= high:
        return min(high, max(low, value)), end, ERANGE
    if negative and unsigned:
        value = -value % 2**64
    return value, end, INITIAL


def strings(a, b):
    a, b = a.partition(b"\0")[0], b.partition(b"\0")[0]
    return (a > b) - (a < b), len(a)


def vectors():
    yield "empty", b"", b""
    yield "prefix", b"a", b"ab"
    yield "high-byte", b"\xff", b"\x7f"
    yield "utf8", "é雪".encode(), "é".encode()
    yield "embedded", b"12\0x", b"12\0y"
    yield "boundary", b"17", b"17"
    yield "end-offset", SPACE + b"-42!", b""
    yield "no-digits", b" -x", b"-"
    for s in (b"0", b"08", b"0779", b"0x", b"-0Xg", b" +0x1f!", b"-1"):
        yield "prefix-" + s.hex(), s, b"0"
    for limit in (2**63-1, 2**63, -2**63, -2**63-1, 2**64-1, 2**64,
                  1-2**64, -2**64, 2**80):
        for fmt in ("d", "#x", "o"):
            s = format(limit, fmt)
            if fmt == "o":
                s = ("-0" if limit < 0 else "0") + s.lstrip("-")
            yield f"limit-{limit}-{fmt}", s.encode() + b"!", b""
    rng = random.Random(SEED)
    for i in range(10_000):
        a = rng.randbytes(rng.randrange(48))
        if i % 4:
            head = rng.choice([b"", SPACE, b" "]) + rng.choice([b"", b"+", b"-"])
            prefix = rng.choice([b"", b"0", b"0X", b"0x"])
            digits = rng.choice([b"01234567", b"0123456789", b"0123456789abcdefABCDEF"])
            a = head + prefix + bytes(rng.choices(digits, k=rng.randrange(48))) + a
        b = rng.randbytes(rng.randrange(24))
        if i % 3 == 0:
            b = a[:rng.randrange(len(a)+1)] + b
        yield f"seed-{i}", a, b
